// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outpost NPCs in the simulation: spawning one NPC from its human prefab
//! (body, team, items, AI settings, the outpost NPC table), the campaign
//! interaction state of a character (service types from the prefab, `Talk`
//! and `Examine` from events), the "allowed" and "available" rules, the
//! NPC interaction handler with its wait routine, and the stay-at-counter
//! order. What players see (markers, hints, the windows) is the client's.
//!
//! Rules: `docs/specs/outpost-generation.md` §18.4, §18.8;
//! `docs/specs/npc-interactions.md` §1.1–§1.3, §2.1–§2.2, §4.1, §11 items
//! 1–2; `docs/specs/ai-human.md` §11.9 (forced orders), §11.10
//! (campaign interaction available), §6.8 (hostile faction).
//!
//! Abyssal deviations (user decision 2026-12-21, `npc-interactions.md`
//! "Decided"): [`NpcTweaks`] (both on by default) give a service NPC its
//! service back after an event released it as a speaker and send a
//! merchant back to its counter after a visit; off = the original.
//!
//! Not modelled (hooks): hearing, report range, weapon search range, aim
//! speed and accuracy, the health multiplier, experience, infinite items,
//! the outpost NPC ID card tag, the commander (§18.5), multiplayer
//! (unkillable NPCs, entity events).

use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::jobs::{CharacterInfo, IdleBehavior, Team};
use abyssal_content::outposts::npcs::{HumanPrefab, NpcBehavior, NpcItem};
use abyssal_core::random::{MtRandom, random_index, string_to_int, weighted_index};
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use crate::EntityId;
use crate::sim::ai::objective::Kind;
use crate::sim::ai::objectives::loops::LoopKind;
use crate::sim::characters::{Character, SpawnError};
use crate::sim::crew::{Order, OrderTarget};
use crate::sim::info::{InfoLibrary, SpawnPoint, SyncedRng};
use crate::sim::{Simulation, Unsynced};

// Matches original behaviour: the wait routine ends beyond 300 px
// (`npc-interactions.md` §4.1).
const WAIT_DISTANCE: f32 = 300.0;
// Matches original behaviour: the spawn offset radius and the hull margin
// (`outpost-generation.md` §18.8).
const SPAWN_RADIUS: f32 = 100.0;
const HULL_MARGIN: f32 = 50.0;
// Matches original behaviour: hostile below a normalised reputation of 0.2
// (`ai-human.md` §6.8, `npc-interactions.md` §1.2).
const HOSTILE_REPUTATION: f32 = 0.2;

/// Campaign interaction types (`npc-interactions.md` §1.1; wire values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum InteractionType {
    /// No interaction, no marker.
    #[default]
    None = 0,
    /// A conversation waits for this speaker.
    Talk = 1,
    /// A trigger waits for the player.
    Examine = 2,
    /// Campaign map tab (no vanilla NPC).
    Map = 3,
    /// HR manager.
    Crew = 4,
    /// Merchant.
    Store = 5,
    /// Submarine upgrades.
    Upgrade = 6,
    /// Submarine sales.
    PurchaseSub = 7,
    /// Doctor.
    MedicalClinic = 8,
    /// Purchased goods (items).
    Cargo = 9,
}

impl InteractionType {
    /// Every type in wire order.
    pub const ALL: [Self; 10] = [
        Self::None,
        Self::Talk,
        Self::Examine,
        Self::Map,
        Self::Crew,
        Self::Store,
        Self::Upgrade,
        Self::PurchaseSub,
        Self::MedicalClinic,
        Self::Cargo,
    ];

    /// The data name (`campaigninteractiontype`, style and text suffixes).
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Talk => "Talk",
            Self::Examine => "Examine",
            Self::Map => "Map",
            Self::Crew => "Crew",
            Self::Store => "Store",
            Self::Upgrade => "Upgrade",
            Self::PurchaseSub => "PurchaseSub",
            Self::MedicalClinic => "MedicalClinic",
            Self::Cargo => "Cargo",
        }
    }

    /// Parses a data value (case-insensitive); unknown values are `None`.
    pub fn parse(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|t| t.name().eq_ignore_ascii_case(value.trim()))
            .unwrap_or_default()
    }

    /// Disabled while the NPC is in a hostile faction (§1.1): everything
    /// but `None`, `Store` and `Examine`.
    pub fn disabled_by_hostility(self) -> bool {
        !matches!(self, Self::None | Self::Store | Self::Examine)
    }

    /// A service type (not `None`, `Talk` or `Examine`).
    pub fn is_service(self) -> bool {
        !matches!(self, Self::None | Self::Talk | Self::Examine)
    }

    /// The hover hint key (`CampaignInteraction.<type>`).
    pub fn hint_key(self) -> String {
        format!("CampaignInteraction.{}", self.name())
    }
}

/// An outpost NPC: what its human prefab gave it and its campaign
/// interaction state (`npc-interactions.md` §1.2).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct OutpostNpc {
    /// Human prefab identifier.
    pub prefab: String,
    /// The prefab's `tags`.
    pub tags: Vec<String>,
    /// The prefab's store identifiers.
    pub store_identifiers: Vec<String>,
    /// The NPC's faction (the prefab's `faction`, may be empty).
    pub faction: String,
    /// Idle behaviour.
    pub behavior: IdleBehavior,
    /// The outpost modules it prefers while idle, lower case.
    pub preferred_modules: Vec<String>,
    /// The current service type (`None` outside campaigns or after an
    /// event took it, §2.2).
    pub service: InteractionType,
    /// Merchant identifier (store key) of `Store` NPCs.
    pub merchant: String,
    /// The player cannot open its health window (§2.1 step 3).
    pub health_window_disabled: bool,
    /// The idle objective's stay-in-hull hull.
    pub stay_hull: Option<Entity>,
    /// The counter position of the stay order (world).
    pub stay: Option<[f32; 2]>,
    /// The stay order still has to be given (the controller is created by
    /// the AI stage).
    pub stay_pending: bool,
    /// An event offered an interaction on this NPC at the last update.
    pub speaker: bool,
    /// Identity hash of its info (killed-character records).
    pub identity_hash: i32,
    /// Aim and weapon search values.
    pub fight: crate::sim::ai::conduct::FightStats,
    /// Items it never runs out of (`infinite`), identifiers.
    pub endless: Vec<String>,
    /// It lives in the outpost (else a mission brought it along): its death
    /// is recorded at the location.
    pub of_outpost: bool,
    /// It lives in the player's outpost for good (Home & Harbor).
    pub resident: bool,
}

/// Abyssal switches for the quirks that hurt play (`npc-interactions.md`
/// §11 items 1–2; on = Abyssal's fix).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NpcTweaks {
    /// A service NPC gets its service back when an event releases it.
    pub restore_service_after_event: bool,
    /// A merchant returns to its counter after a visit.
    pub return_to_counter: bool,
}

impl Default for NpcTweaks {
    fn default() -> Self {
        Self {
            restore_service_after_event: true,
            return_to_counter: true,
        }
    }
}

/// One running wait routine (§4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WaitRoutine {
    npc: Entity,
    player: Entity,
}

/// A faction's standing as the hostility rule needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct FactionReputation {
    /// Identifier.
    pub identifier: String,
    /// Reputation.
    pub value: f32,
    /// Minimum.
    pub min: f32,
    /// Maximum.
    pub max: f32,
}

impl FactionReputation {
    /// Normalised reputation (0 at the minimum, 1 at the maximum).
    pub fn normalized(&self) -> f32 {
        if self.max > self.min {
            (self.value - self.min) / (self.max - self.min)
        } else {
            0.5
        }
    }
}

/// NPC state of the round.
#[derive(Resource, Debug, Default)]
pub struct NpcState {
    waits: Vec<WaitRoutine>,
    /// The quirk switches.
    pub tweaks: NpcTweaks,
    /// Campaign round (interaction types are assigned only then).
    pub campaign: bool,
    /// Outpost level (friendly NPCs without a faction take the outpost's).
    pub outpost_level: bool,
    /// The current location's faction.
    pub outpost_faction: Option<String>,
    /// Faction reputations (campaign).
    pub factions: Vec<FactionReputation>,
    /// The loaded level's outpost belongs to the player team
    /// (`ai-human.md` §6.5.1 step 1, §6.8).
    pub team1_outpost: bool,
    /// NPCs whose wait routine ended since the last call (the client
    /// closes the campaign interface).
    ended: Vec<EntityId>,
}

/// What the round builder hands over for one NPC (§18.4).
#[derive(Debug, Clone)]
pub struct NpcSpawn {
    /// The human prefab.
    pub prefab: Arc<HumanPrefab>,
    /// Its info (created by the caller on the synced stream, §18.3).
    pub info: CharacterInfo,
    /// The spawn point found by the event spawn-point search (§18.7),
    /// with its world position.
    pub point: Option<(SpawnPoint, [f32; 2])>,
    /// The outpost's hulls (outpost subs, list order): id and world rect
    /// (left, top, width, height; y up) for the fallback pick and the
    /// clamp (§18.4 step 2, §18.8).
    pub hulls: Vec<(EntityId, [f32; 4])>,
    /// Campaign game mode (§2.1).
    pub campaign: bool,
    /// The outpost parameters' `allowstealing`.
    pub allow_stealing: bool,
}

fn fight_stats(prefab: &HumanPrefab) -> crate::sim::ai::conduct::FightStats {
    crate::sim::ai::conduct::FightStats {
        aim_speed: prefab.aim_speed.max(0.01),
        aim_accuracy: prefab.aim_accuracy.clamp(0.0, 1.0),
        find_weapons_range: prefab.find_weapons_range,
    }
}

fn endless_items(prefab: &HumanPrefab) -> Vec<String> {
    fn walk(list: &[NpcItem], out: &mut Vec<String>) {
        for i in list {
            if i.infinite {
                out.push(i.identifier.clone());
            }
            walk(&i.children, out);
        }
    }
    let mut out = Vec::new();
    for set in &prefab.item_sets {
        walk(&set.items, &mut out);
    }
    out
}

fn preferred_modules(prefab: &HumanPrefab) -> Vec<String> {
    prefab
        .preferred_outpost_module_types
        .iter()
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect()
}

fn behavior_of(b: NpcBehavior) -> IdleBehavior {
    match b {
        NpcBehavior::Passive => IdleBehavior::Passive,
        NpcBehavior::StayInHull => IdleBehavior::StayInHull,
        NpcBehavior::Patrol => IdleBehavior::Patrol,
    }
}

fn contains(rect: &[f32; 4], p: [f32; 2]) -> bool {
    p[0] >= rect[0] && p[0] <= rect[0] + rect[2] && p[1] <= rect[1] && p[1] >= rect[1] - rect[3]
}

/// §18.8: the clamp inside a hull with a margin on every side (a hull
/// narrower than twice the margin keeps its centre).
pub fn clamp_in_hull(p: [f32; 2], rect: &[f32; 4]) -> [f32; 2] {
    let (l, r) = (rect[0] + HULL_MARGIN, rect[0] + rect[2] - HULL_MARGIN);
    let (b, t) = (rect[1] - rect[3] + HULL_MARGIN, rect[1] - HULL_MARGIN);
    let x = if l <= r {
        p[0].clamp(l, r)
    } else {
        rect[0] + rect[2] / 2.0
    };
    let y = if b <= t {
        p[1].clamp(b, t)
    } else {
        rect[1] - rect[3] / 2.0
    };
    [x, y]
}

/// The registration keys of an NPC in the outpost NPC table (§1.3):
/// `outpostnpc`, the prefab identifier and every prefab tag, lower case,
/// without duplicates.
pub fn table_keys(prefab: &HumanPrefab) -> Vec<String> {
    let mut keys = vec!["outpostnpc".to_owned(), prefab.identifier.to_lowercase()];
    for t in &prefab.tags {
        let t = t.trim().to_lowercase();
        if !t.is_empty() && !keys.contains(&t) {
            keys.push(t);
        }
    }
    keys
}

/// The store key of a merchant prefab (§2.1 step 2): the store list joined
/// with `;`, else the prefab identifier.
pub fn store_key(prefab: &HumanPrefab) -> String {
    let key = prefab.store_identifiers.join(";");
    if key.is_empty() {
        prefab.identifier.clone()
    } else {
        key
    }
}

/// The effective interaction type of a character: an event's `Talk` or
/// `Examine` overwrites the service type (§2.2–§2.3).
pub fn interaction_type(world: &World, e: Entity) -> InteractionType {
    if let Some(m) = world.get_resource::<crate::sim::events::EventManager>() {
        let mut found = None;
        for x in &m.shared.interactions {
            if x.npc == e {
                if x.talk {
                    return InteractionType::Talk;
                }
                found = Some(InteractionType::Examine);
            }
        }
        if let Some(t) = found {
            return t;
        }
    }
    world
        .get::<OutpostNpc>(e)
        .map_or(InteractionType::None, |n| n.service)
}

/// "In hostile faction" (`ai-human.md` §6.8): campaign only; the NPC's
/// faction, or the outpost's faction for a friendly NPC without one in an
/// outpost level, has normalised reputation < 0.2.
pub fn in_hostile_faction(world: &World, e: Entity) -> bool {
    let Some(state) = world.get_resource::<NpcState>() else {
        return false;
    };
    if !state.campaign
        || crate::sim::ai::conduct::ceasefire(world, e)
        || crate::sim::ai::conduct::is_escorted(world, e)
    {
        return false;
    }
    let own = world
        .get::<OutpostNpc>(e)
        .map(|n| n.faction.clone())
        .filter(|f| !f.trim().is_empty());
    let faction = own.or_else(|| {
        let friendly = crate::sim::info::team_of(world, e) == Team::FriendlyNpc;
        (state.outpost_level && friendly)
            .then(|| state.outpost_faction.clone())
            .flatten()
    });
    let Some(f) = faction else {
        return false;
    };
    state
        .factions
        .iter()
        .find(|r| r.identifier.eq_ignore_ascii_case(&f))
        .is_some_and(|r| r.normalized() < HOSTILE_REPUTATION)
}

/// The character has a human AI (`ai-human.md` §6.1 step 10): a bot in the
/// AI table, or an outpost NPC (whose controller may be taken out of the
/// table while the AI stage runs it).
pub fn has_human_ai(world: &World, e: Entity) -> bool {
    world.get::<OutpostNpc>(e).is_some()
        || world
            .get_resource::<crate::sim::ai::HumanAis>()
            .is_some_and(|a| a.0.contains_key(&e))
}

/// A human who does not care how the crew stands with its faction (crews of
/// submarine encounters, `missions.md` §7.9).
#[derive(bevy_ecs::prelude::Component, Debug, Clone, Copy)]
pub struct IgnoresFactionHostility;

/// "Aggressive due to faction" (`ai-human.md` §6.8): in a hostile faction
/// and not ignoring faction hostility.
pub fn aggressive_due_to_faction(world: &World, e: Entity) -> bool {
    in_hostile_faction(world, e) && world.get::<IgnoresFactionHostility>(e).is_none()
}

/// A friendly outpost level (§6.1 step 10): an outpost level of a campaign
/// whose outpost faction is not hostile.
pub fn friendly_outpost_level(world: &World) -> bool {
    let Some(state) = world.get_resource::<NpcState>() else {
        return false;
    };
    if !(state.campaign && state.outpost_level) {
        return false;
    }
    let Some(f) = state
        .outpost_faction
        .as_deref()
        .filter(|f| !f.trim().is_empty())
    else {
        return true;
    };
    !state
        .factions
        .iter()
        .find(|r| r.identifier.eq_ignore_ascii_case(f))
        .is_some_and(|r| r.normalized() < HOSTILE_REPUTATION)
}

/// The loaded level's outpost belongs to the player team
/// (`Level.IsLoadedTeam1Outpost`).
pub fn team1_outpost_level(world: &World) -> bool {
    world
        .get_resource::<NpcState>()
        .is_some_and(|s| s.outpost_level && s.team1_outpost)
}

/// The loaded level is an outpost of people who are not of the player team.
pub fn outpost_of_others(world: &World) -> bool {
    world
        .get_resource::<NpcState>()
        .is_some_and(|s| s.outpost_level && !s.team1_outpost)
}

/// The reputation with the outpost's faction; `None` without a campaign or
/// faction.
fn outpost_standing(world: &World) -> Option<&FactionReputation> {
    let f = outpost_faction(world)?;
    let state = world.get_resource::<NpcState>()?;
    state
        .factions
        .iter()
        .find(|r| r.identifier.eq_ignore_ascii_case(f))
}

/// The faction of a campaign's current location.
pub fn outpost_faction(world: &World) -> Option<&str> {
    let state = world.get_resource::<NpcState>().filter(|s| s.campaign)?;
    state.outpost_faction.as_deref().filter(|f| !f.is_empty())
}

/// How well the outpost's faction thinks of the crew (0…1).
pub fn outpost_opinion(world: &World) -> Option<f32> {
    outpost_standing(world).map(FactionReputation::normalized)
}

/// The reputation's value.
pub fn outpost_reputation(world: &World) -> Option<f32> {
    outpost_standing(world).map(|r| r.value)
}

/// The character is talking to an outpost NPC.
pub fn in_conversation(world: &World, e: Entity) -> bool {
    world
        .get_resource::<NpcState>()
        .is_some_and(|s| s.waits.iter().any(|w| w.player == e))
}

/// "Custom interaction allowed" (§1.2).
pub fn interaction_allowed(world: &World, e: Entity) -> bool {
    let t = interaction_type(world, e);
    if t == InteractionType::None {
        return false;
    }
    if t.disabled_by_hostility() && in_hostile_faction(world, e) {
        return false;
    }
    world
        .get::<Character>(e)
        .is_some_and(|c| !c.removed && !c.incapacitated && c.stun <= 0.0)
}

/// "Campaign interaction available" (§1.2, `ai-human.md` §11.10).
pub fn interaction_available(world: &World, e: Entity) -> bool {
    let Some(c) = world.get::<Character>(e) else {
        return false;
    };
    if c.removed {
        return false;
    }
    let t = interaction_type(world, e);
    if !t.is_service() {
        return true;
    }
    if c.incapacitated {
        return false;
    }
    let Some(ai) = world
        .get_resource::<crate::sim::ai::HumanAis>()
        .and_then(|a| a.0.get(&e))
    else {
        return true;
    };
    !ai.manager
        .current_objective()
        .is_some_and(|o| match &o.kind {
            Kind::Combat(_) | Kind::FindSafety(_) => true,
            Kind::Loop(l) => matches!(
                l.kind,
                LoopKind::Extinguish | LoopKind::FightIntruders { .. } | LoopKind::FixLeaks { .. }
            ),
            _ => false,
        })
}

fn position(world: &World, e: Entity) -> Option<[f32; 2]> {
    crate::sim::effects::target::target_position(world, crate::sim::effects::Target::Character(e))
}

/// What the client needs to know about a character offering a campaign
/// interaction (or an outpost NPC without one).
#[derive(Debug, Clone, PartialEq)]
pub struct NpcView {
    /// The character.
    pub id: EntityId,
    /// Effective type.
    pub kind: InteractionType,
    /// Custom interaction allowed (§1.2).
    pub allowed: bool,
    /// Campaign interaction available (§1.2).
    pub available: bool,
    /// Human prefab identifier (outpost NPCs).
    pub prefab: Option<String>,
    /// Store identifiers of the prefab (title fallback).
    pub store_identifiers: Vec<String>,
    /// Merchant identifier (`Store`).
    pub merchant: String,
    /// The NPC's faction.
    pub faction: String,
    /// Health window disabled.
    pub health_window_disabled: bool,
    /// It lives in the player's outpost.
    pub resident: bool,
}

fn view_of(world: &World, e: Entity) -> Option<NpcView> {
    let id = world.get::<Character>(e)?.id;
    let npc = world.get::<OutpostNpc>(e);
    let kind = interaction_type(world, e);
    if npc.is_none() && kind == InteractionType::None {
        return None;
    }
    Some(NpcView {
        id,
        kind,
        allowed: interaction_allowed(world, e),
        available: interaction_available(world, e),
        prefab: npc.map(|n| n.prefab.clone()),
        store_identifiers: npc.map(|n| n.store_identifiers.clone()).unwrap_or_default(),
        merchant: npc.map(|n| n.merchant.clone()).unwrap_or_default(),
        faction: npc.map(|n| n.faction.clone()).unwrap_or_default(),
        health_window_disabled: npc.is_some_and(|n| n.health_window_disabled),
        resident: npc.is_some_and(|n| n.resident),
    })
}

/// Health window disabled for a character (§2.1 step 3).
pub fn health_window_disabled(world: &World, e: Entity) -> bool {
    world
        .get::<OutpostNpc>(e)
        .is_some_and(|n| n.health_window_disabled)
}

/// Builds the round's NPC state.
pub(crate) fn build(world: &mut World) {
    world.insert_resource(NpcState::default());
}

fn wait_order(world: &World, target: OrderTarget) -> Option<Order> {
    let prefabs = world
        .get_resource::<crate::sim::crew::CrewState>()?
        .prefabs
        .clone();
    let prefab = prefabs.get("wait")?.clone();
    let mut o = Order::new(prefab);
    o.target = target;
    Some(o)
}

/// The stay order (§2.1 step 5): a forced repeating go-to to the counter,
/// close enough 100, no diving gear, walking.
fn give_stay_order(world: &mut World, e: Entity, at: [f32; 2]) -> bool {
    let Some(order) = wait_order(
        world,
        OrderTarget::Position {
            pos: at,
            hull: None,
        },
    ) else {
        return false;
    };
    crate::sim::ai::controller::set_forced_order(world, e, Some(&order), |o| {
        if let Kind::GoTo(g) = &mut o.kind {
            g.gear = crate::sim::ai::objectives::goto::GearRule::Skip;
            g.force_walk = true;
        }
    })
}

fn is_wait_on(world: &World, npc: Entity) -> bool {
    let Some(ai) = world
        .get_resource::<crate::sim::ai::HumanAis>()
        .and_then(|a| a.0.get(&npc))
    else {
        return false;
    };
    let id = world.get::<Character>(npc).map(|c| c.id);
    ai.manager
        .forced_order()
        .is_some_and(|o| o.identifier() == "wait" && o.target_entity() == id && id.is_some())
}

/// The NPC update of a tick (campaign stage, after the events): pending
/// stay orders, speakers released by events, the wait routines.
pub(crate) fn update(sim: &mut Simulation) {
    let world = sim.world_mut();
    if !world.contains_resource::<NpcState>() {
        return;
    }
    let tweaks = world.resource::<NpcState>().tweaks;
    // Stay orders and speakers.
    let npcs: Vec<Entity> = {
        let mut q = world.query::<(Entity, &OutpostNpc)>();
        let mut v: Vec<Entity> = q.iter(world).map(|(e, _)| e).collect();
        v.sort_by_key(|e| e.index());
        v
    };
    let interactions: Vec<Entity> = world
        .get_resource::<crate::sim::events::EventManager>()
        .map(|m| m.shared.interactions.iter().map(|x| x.npc).collect())
        .unwrap_or_default();
    for e in npcs {
        let Some(n) = world.get::<OutpostNpc>(e).cloned() else {
            continue;
        };
        let alive = world
            .get::<Character>(e)
            .is_some_and(|c| c.alive && !c.removed);
        if n.stay_pending
            && alive
            && let Some(at) = n.stay
            && give_stay_order(world, e, at)
            && let Some(mut m) = world.get_mut::<OutpostNpc>(e)
        {
            m.stay_pending = false;
        }
        let offered = interactions.contains(&e);
        if offered != n.speaker
            && let Some(mut m) = world.get_mut::<OutpostNpc>(e)
        {
            m.speaker = offered;
            // §2.2: released as a speaker → the type becomes `None`
            // (the original), or keeps its service (Abyssal switch).
            if !offered && !tweaks.restore_service_after_event {
                m.service = InteractionType::None;
            }
        }
    }
    // Wait routines (§4.1).
    let waits = std::mem::take(&mut world.resource_mut::<NpcState>().waits);
    let mut keep = Vec::new();
    for w in waits {
        let removed =
            |world: &World, e: Entity| world.get::<Character>(e).is_none_or(|c| c.removed);
        let mut go_on = !removed(world, w.npc) && !removed(world, w.player);
        if go_on {
            let (a, b) = (position(world, w.npc), position(world, w.player));
            go_on = match (a, b) {
                (Some(a), Some(b)) => (a[0] - b[0]).hypot(a[1] - b[1]) < WAIT_DISTANCE,
                _ => false,
            };
        }
        go_on = go_on
            && is_wait_on(world, w.npc)
            && interaction_available(world, w.npc)
            && world
                .get::<Character>(w.player)
                .is_some_and(|c| !c.incapacitated);
        if go_on {
            if let (Some(a), Some(b)) = (position(world, w.npc), position(world, w.player)) {
                crate::sim::ai::objectives::face(world, w.npc, a[0], b[0]);
            }
            keep.push(w);
            continue;
        }
        // Ended: the client closes the interface; the forced order is
        // cleared (and the counter order given back with the switch).
        if let Some(id) = world.get::<Character>(w.npc).map(|c| c.id) {
            world.resource_mut::<NpcState>().ended.push(id);
        }
        if !removed(world, w.npc) {
            crate::sim::ai::controller::set_forced_order(world, w.npc, None, |_| {});
            if tweaks.return_to_counter
                && let Some(mut m) = world.get_mut::<OutpostNpc>(w.npc)
                && m.stay.is_some()
            {
                m.stay_pending = true;
            }
        }
    }
    world.resource_mut::<NpcState>().waits = keep;
}

impl Simulation {
    /// Spawns one outpost NPC (`outpost-generation.md` §18.4): reseeds the
    /// synced stream with the info's name, the fallback hull pick, the
    /// offset, the body on team `FriendlyNpc`, the NPC table, the item set
    /// and the AI and campaign interaction settings.
    pub fn spawn_outpost_npc(
        &mut self,
        characters: &CharacterPrefabs,
        spawn: NpcSpawn,
    ) -> Result<EntityId, SpawnError> {
        let NpcSpawn {
            prefab,
            mut info,
            point,
            hulls,
            campaign,
            allow_stealing,
        } = spawn;
        // Step 1.
        let seed = string_to_int(&info.name);
        let mut synced = MtRandom::new(seed).unwrap_or_else(|_| MtRandom::from_u32(0));
        // Step 2.
        let base = match &point {
            Some((_, at)) => Some(*at),
            None => random_index(&mut synced, hulls.len()).map(|i| {
                let r = hulls[i].1;
                [r[0] + r[2] / 2.0, r[1] - r[3] / 2.0]
            }),
        };
        let base = base.unwrap_or([0.0; 2]);
        // §18.8: unsynced offset, clamped inside the hull at the point.
        let offset = {
            let mut u = self.world_mut().resource_mut::<Unsynced>();
            abyssal_core::random::vector(&mut u.0, SPAWN_RADIUS)
        };
        let hull = hulls.iter().find(|(_, r)| contains(r, base)).copied();
        let mut at = [base[0] + offset[0], base[1] + offset[1]];
        if let Some((_, r)) = &hull {
            at = clamp_in_hull(at, r);
        }
        // Step 3.
        info.team = Team::FriendlyNpc;
        info.start_items_given = true;
        let hash = info.identity_hash();
        self.world_mut().insert_resource(SyncedRng(synced));
        let id = self.spawn_with_info(characters, info, at)?;
        let Some(e) = crate::sim::ai::items::entity_of(self.world(), id) else {
            return Ok(id);
        };
        if let Some(mut n) = self
            .world_mut()
            .get_resource_mut::<crate::sim::events::world::OutpostNpcs>()
        {
            for k in table_keys(&prefab) {
                let list = n.0.entry(k).or_default();
                if !list.contains(&e) {
                    list.push(e);
                }
            }
        }
        // Steps 4–5: items, AI and campaign interaction.
        self.give_prefab_items(id, &prefab, point.as_ref().map(|(p, _)| p), allow_stealing);
        // Step 5: AI and campaign interaction.
        let kind = InteractionType::parse(&prefab.campaign_interaction_type);
        let behavior = behavior_of(prefab.behavior);
        let stay_hull = (behavior == IdleBehavior::StayInHull && point.is_some())
            .then(|| hull.and_then(|(h, _)| crate::sim::ai::items::entity_of(self.world(), h)))
            .flatten();
        let service = if campaign {
            kind
        } else {
            InteractionType::None
        };
        let npc = OutpostNpc {
            prefab: prefab.identifier.clone(),
            tags: prefab.tags.clone(),
            store_identifiers: prefab.store_identifiers.clone(),
            faction: prefab.faction.clone(),
            behavior,
            preferred_modules: preferred_modules(&prefab),
            service,
            merchant: if service == InteractionType::Store {
                store_key(&prefab)
            } else {
                String::new()
            },
            health_window_disabled: service.is_service(),
            stay_hull,
            stay: (kind != InteractionType::None)
                .then(|| point.as_ref().map(|(_, at)| *at))
                .flatten(),
            stay_pending: kind != InteractionType::None && point.is_some(),
            speaker: false,
            identity_hash: hash,
            fight: fight_stats(&prefab),
            endless: endless_items(&prefab),
            of_outpost: true,
            resident: false,
        };
        self.world_mut().entity_mut(e).insert(npc);
        Ok(id)
    }

    /// Makes somebody an inhabitant of the player's outpost (Home & Harbor):
    /// they keep to it, belong to no faction, bear no grudge and offer no
    /// service. A job that only outpost people have becomes `common`, with
    /// the skills they have.
    pub fn make_dweller(
        &mut self,
        character: EntityId,
        common: Option<&Arc<abyssal_content::jobs::JobPrefab>>,
    ) {
        let Some(e) = crate::sim::ai::items::entity_of(self.world(), character) else {
            return;
        };
        let Some(mut info) = self.character_info(character).cloned() else {
            return;
        };
        info.team = Team::FriendlyNpc;
        if let (Some(job), Some(common)) = (&mut info.job, common)
            && job.prefab.hidden
        {
            job.prefab = Arc::clone(common);
            job.variant = 0;
        }
        let behavior = info.job.as_ref().map(|j| j.prefab.idle_behavior);
        let identity_hash = info.identity_hash();
        self.set_character_info(character, info);
        let old = self.world().get::<OutpostNpc>(e).cloned();
        let world = self.world_mut();
        crate::sim::ai::controller::set_forced_order(world, e, None, |_| {});
        world.entity_mut(e).insert(OutpostNpc {
            prefab: String::new(),
            tags: Vec::new(),
            store_identifiers: Vec::new(),
            faction: String::new(),
            behavior: behavior.unwrap_or_default(),
            preferred_modules: Vec::new(),
            service: InteractionType::None,
            merchant: String::new(),
            health_window_disabled: false,
            stay_hull: None,
            stay: None,
            stay_pending: false,
            speaker: old.as_ref().is_some_and(|o| o.speaker),
            identity_hash,
            fight: old.map(|o| o.fight).unwrap_or_default(),
            endless: Vec::new(),
            of_outpost: true,
            resident: true,
        });
        self.clear_orders(character);
        let world = self.world_mut();
        crate::sim::ai::controller::stay_in(world, e, None);
        crate::sim::ai::controller::begin_anew(world, e);
    }

    /// An inhabitant does not live in the player's outpost any more; they
    /// stay for this round.
    pub fn end_residence(&mut self, character: EntityId) {
        self.set_workplace(character, None);
        if let Some(e) = crate::sim::ai::items::entity_of(self.world(), character)
            && let Some(mut n) = self.world_mut().get_mut::<OutpostNpc>(e)
        {
            n.resident = false;
        }
    }

    /// An inhabitant of the player's outpost joins the crew, with another
    /// job if one is given and the skills they have.
    pub fn dweller_to_crew(
        &mut self,
        character: EntityId,
        job: Option<&Arc<abyssal_content::jobs::JobPrefab>>,
    ) -> bool {
        use crate::sim::ai::controller;
        self.set_workplace(character, None);
        let entity = crate::sim::ai::items::entity_of(self.world(), character);
        let info = self.character_info(character).cloned();
        let (Some(e), Some(mut info)) = (entity, info) else {
            return false;
        };
        info.team = Team::Team1;
        if let (Some(own), Some(new)) = (&mut info.job, job) {
            own.prefab = Arc::clone(new);
            own.variant = 0;
        }
        self.set_character_info(character, info);
        self.clear_orders(character);
        let world = self.world_mut();
        controller::set_forced_order(world, e, None, |_| {});
        world.entity_mut(e).remove::<OutpostNpc>();
        controller::stay_in(world, e, None);
        controller::begin_anew(world, e);
        self.wear_headset(character, true);
        self.add_to_crew(character)
    }

    /// A crew member stays in the player's outpost and lives there.
    pub fn crew_to_dweller(
        &mut self,
        character: EntityId,
        common: Option<&Arc<abyssal_content::jobs::JobPrefab>>,
    ) {
        self.remove_from_crew(character, true, true);
        self.make_dweller(character, common);
        self.wear_headset(character, false);
    }

    /// Matches original behaviour: who joins the crew puts the headset on,
    /// who leaves it takes it off.
    fn wear_headset(&mut self, character: EntityId, on: bool) {
        let world = self.world();
        let is = |id: &EntityId| {
            crate::sim::ai::items::entity_of(world, *id)
                .is_some_and(|e| crate::sim::ai::items::matches(world, e, "headset"))
        };
        let Some(headset) = self.carried_items(character).into_iter().find(is) else {
            return;
        };
        if on {
            self.equip_item(character, headset);
        } else {
            self.take_off_item(character, headset);
        }
    }

    /// Gives a human the items of its prefab (`outpost-generation.md` §18.4
    /// step 4): a weighted item set on the synced stream.
    pub(crate) fn give_prefab_items(
        &mut self,
        id: EntityId,
        prefab: &HumanPrefab,
        point: Option<&SpawnPoint>,
        allow_stealing: bool,
    ) {
        let sets: Vec<f32> = prefab.item_sets.iter().map(|s| s.commonness).collect();
        let pick = {
            let mut s = self.world_mut().resource_mut::<SyncedRng>();
            weighted_index(&mut s.0, &sets)
        };
        if let Some(k) = pick {
            for item in &prefab.item_sets[k].items {
                for _ in 0..item.amount.max(0) {
                    self.create_npc_item(id, item, None, point, allow_stealing);
                }
            }
        }
    }

    /// The AI settings of a human prefab for a mission's human
    /// (`missions.md` §6.3.1): behaviour, and the hull of its point to stay
    /// in. It offers no campaign service.
    pub(crate) fn init_prefab_human(
        &mut self,
        id: EntityId,
        prefab: &HumanPrefab,
        point: Option<&(SpawnPoint, [f32; 2])>,
    ) {
        let Some(e) = crate::sim::ai::items::entity_of(self.world(), id) else {
            return;
        };
        let behavior = behavior_of(prefab.behavior);
        let stay_hull = point
            .filter(|_| behavior == IdleBehavior::StayInHull)
            .and_then(|(_, at)| crate::sim::effects::target::hull_at(self.world(), *at));
        let identity_hash = self
            .character_info(id)
            .map_or(0, CharacterInfo::identity_hash);
        self.world_mut().entity_mut(e).insert(OutpostNpc {
            prefab: prefab.identifier.clone(),
            tags: prefab.tags.clone(),
            store_identifiers: Vec::new(),
            faction: prefab.faction.clone(),
            behavior,
            preferred_modules: preferred_modules(prefab),
            service: InteractionType::None,
            merchant: String::new(),
            health_window_disabled: false,
            stay_hull,
            stay: None,
            stay_pending: false,
            speaker: false,
            identity_hash,
            fight: fight_stats(prefab),
            endless: endless_items(prefab),
            of_outpost: false,
            resident: false,
        });
    }

    pub(crate) fn create_npc_item(
        &mut self,
        character: EntityId,
        item: &NpcItem,
        parent: Option<EntityId>,
        point: Option<&SpawnPoint>,
        allow_stealing: bool,
    ) {
        let Some(prefab) = self
            .world()
            .resource::<InfoLibrary>()
            .find(&item.identifier)
        else {
            tracing::error!(
                "outpost NPC item \"{}\": matching item prefab not found",
                item.identifier
            );
            return;
        };
        let Some(c) = crate::sim::ai::items::entity_of(self.world(), character) else {
            return;
        };
        let sub = self
            .world()
            .get::<crate::sim::characters::Ragdoll>(c)
            .and_then(|r| r.sub);
        let at = position(self.world(), c).unwrap_or([0.0; 2]);
        let Some(e) = crate::sim::supplies::create_synced(self.world_mut(), prefab, sub, at) else {
            return;
        };
        let Some(id) = crate::sim::ai::items::id_of(self.world(), e) else {
            return;
        };
        let placed = if item.equip {
            self.equip_item(character, id)
        } else {
            self.put_in_character(character, id, None, None)
        };
        if !placed && parent.is_none() {
            tracing::warn!("outpost NPC item \"{}\" did not fit", item.identifier);
        }
        // ID cards: the spawn point and owner, the element's tags.
        let card = self
            .world()
            .resource::<InfoLibrary>()
            .id_cards
            .get(prefab)
            .cloned()
            .flatten();
        if let Some(def) = card {
            self.world_mut()
                .entity_mut(e)
                .insert(crate::sim::info::IdCard::from_element(&def));
            crate::sim::info::idcard::init_card(self.world_mut(), e, c, point);
            for t in &item.tags {
                crate::sim::info::idcard::add_tag(self.world_mut(), e, t);
            }
        }
        // Stealing: spawned in a non-player outpost.
        self.world_mut()
            .entity_mut(e)
            .insert(crate::sim::supplies::PlacedOrigin {
                spawned_in_non_player: true,
                allow_stealing,
                module_index: -1,
                container_index: -1,
            });
        if let Some(parent) = parent {
            self.combine_items(parent, id, None);
        }
        for child in &item.children {
            for _ in 0..child.amount.max(0) {
                self.create_npc_item(character, child, Some(id), point, allow_stealing);
            }
        }
    }

    /// Sets the round's NPC rules: campaign mode, outpost level, the
    /// location's faction and the faction reputations (hostility, §1.2).
    pub fn set_npc_rules(
        &mut self,
        campaign: bool,
        outpost_level: bool,
        outpost_faction: Option<String>,
        factions: Vec<FactionReputation>,
    ) {
        if let Some(mut s) = self.world_mut().get_resource_mut::<NpcState>() {
            s.campaign = campaign;
            s.outpost_level = outpost_level;
            s.outpost_faction = outpost_faction;
            s.factions = factions;
        }
    }

    /// Nothing solid stands between two characters or items (level walls do
    /// not count, `npc-interactions.md` §6.6).
    pub fn clear_line_between(&self, viewer: EntityId, target: EntityId) -> bool {
        use super::ai::{conduct, items, rays};
        let world = self.world();
        let place = |id: EntityId| {
            let e = items::entity_of(world, id)?;
            Some((conduct::position(world, e)?, conduct::sub_of(world, e)))
        };
        let (Some(a), Some(b)) = (place(viewer), place(target)) else {
            return false;
        };
        a.1 == b.1 && rays::clear(world, a, b, Some(target))
    }

    /// The loaded outpost belongs to the player team (`ai-human.md`
    /// §6.5.1 step 1, §6.8: its NPCs never turn on the crew).
    pub fn set_team1_outpost(&mut self, on: bool) {
        if let Some(mut s) = self.world_mut().get_resource_mut::<NpcState>() {
            s.team1_outpost = on;
        }
    }

    /// The Abyssal quirk switches ([`NpcTweaks`]).
    pub fn set_npc_tweaks(&mut self, tweaks: NpcTweaks) {
        if let Some(mut s) = self.world_mut().get_resource_mut::<NpcState>() {
            s.tweaks = tweaks;
        }
    }

    /// Every outpost NPC and every character offering an event interaction,
    /// in character list order.
    pub fn npc_views(&self) -> Vec<NpcView> {
        let world = self.world();
        let Some(order) = world.get_resource::<crate::sim::EntityOrder>() else {
            return Vec::new();
        };
        order
            .characters
            .iter()
            .filter_map(|&e| view_of(world, e))
            .collect()
    }

    /// Whether `a` treats `b` as friendly (`ai-human.md` §6.1).
    pub fn ai_friendly(&self, a: EntityId, b: EntityId) -> Option<bool> {
        let world = self.world();
        let ea = crate::sim::ai::items::entity_of(world, a)?;
        let eb = crate::sim::ai::items::entity_of(world, b)?;
        Some(crate::sim::ai::hulls::friendly(world, ea, eb))
    }

    /// One character's interaction view.
    pub fn npc_view(&self, character: EntityId) -> Option<NpcView> {
        let e = crate::sim::ai::items::entity_of(self.world(), character)?;
        view_of(self.world(), e)
    }

    /// The NPC interaction handler (§4.1) for a service type: refused
    /// (`None`) when not allowed or not available; otherwise the wait
    /// routine starts (unless running for this NPC) and the type whose
    /// window the client opens is returned.
    pub fn npc_interact(&mut self, npc: EntityId, player: EntityId) -> Option<InteractionType> {
        let world = self.world_mut();
        let n = crate::sim::ai::items::entity_of(world, npc)?;
        let p = crate::sim::ai::items::entity_of(world, player)?;
        let kind = interaction_type(world, n);
        if !kind.is_service() || !interaction_allowed(world, n) || !interaction_available(world, n)
        {
            return None;
        }
        let running = world
            .get_resource::<NpcState>()
            .is_some_and(|s| s.waits.iter().any(|w| w.npc == n));
        // An NPC without a human AI gets no routine (the window then stays
        // open until closed by the player).
        if !running
            && let Some(order) = wait_order(world, OrderTarget::Entity(npc))
            && crate::sim::ai::controller::set_forced_order(world, n, Some(&order), |o| {
                if let Kind::GoTo(g) = &mut o.kind {
                    g.gear = crate::sim::ai::objectives::goto::GearRule::Skip;
                }
            })
        {
            if let (Some(a), Some(b)) = (position(world, n), position(world, p)) {
                crate::sim::ai::objectives::face(world, n, a[0], b[0]);
            }
            if let Some(mut s) = world.get_resource_mut::<NpcState>() {
                s.waits.push(WaitRoutine { npc: n, player: p });
            }
        }
        Some(kind)
    }

    /// The NPC currently held by a wait routine for `player`.
    pub fn npc_waiting_for(&self, player: EntityId) -> Option<EntityId> {
        let world = self.world();
        let p = crate::sim::ai::items::entity_of(world, player)?;
        let s = world.get_resource::<NpcState>()?;
        s.waits
            .iter()
            .find(|w| w.player == p)
            .and_then(|w| world.get::<Character>(w.npc).map(|c| c.id))
    }

    /// NPCs whose wait routine ended since the last call (§4.1: the client
    /// closes the campaign interface).
    pub fn take_npc_waits_ended(&mut self) -> Vec<EntityId> {
        self.world_mut()
            .get_resource_mut::<NpcState>()
            .map(|mut s| std::mem::take(&mut s.ended))
            .unwrap_or_default()
    }

    /// Identity hashes of the outpost NPCs that are dead or removed
    /// (`round-flow.md` §9.1 step 4: registered as killed at the location).
    pub fn killed_outpost_npcs(&mut self) -> Vec<i32> {
        let world = self.world_mut();
        let mut q = world.query::<(Entity, &OutpostNpc, &Character)>();
        let mut found: Vec<(Entity, i32)> = q
            .iter(world)
            .filter(|(_, n, c)| n.of_outpost && (c.removed || !c.alive))
            .map(|(e, n, _)| (e, n.identity_hash))
            .collect();
        found.sort_unstable();
        found.into_iter().map(|(_, h)| h).collect()
    }

    /// A character's forced order (`ai-human.md` §11.1): its identifier
    /// and target (tests, debug).
    pub fn forced_order(&self, character: EntityId) -> Option<(String, OrderTarget)> {
        let world = self.world();
        let e = crate::sim::ai::items::entity_of(world, character)?;
        let ai = world
            .get_resource::<crate::sim::ai::HumanAis>()?
            .0
            .get(&e)?;
        ai.manager
            .forced_order()
            .map(|o| (o.identifier().to_owned(), o.target.clone()))
    }

    /// A character's world position (its main limb), for NPC tests and
    /// tools.
    pub fn npc_position(&self, character: EntityId) -> Option<[f32; 2]> {
        let e = crate::sim::ai::items::entity_of(self.world(), character)?;
        position(self.world(), e)
    }

    /// The outpost NPC component of a character (tests, debug).
    pub fn outpost_npc(&self, character: EntityId) -> Option<&OutpostNpc> {
        let e = crate::sim::ai::items::entity_of(self.world(), character)?;
        self.world().get::<OutpostNpc>(e)
    }

    /// The outpost NPCs in character list order.
    pub fn outpost_npc_ids(&self) -> Vec<EntityId> {
        let world = self.world();
        let Some(order) = world.get_resource::<crate::sim::EntityOrder>() else {
            return Vec::new();
        };
        order
            .characters
            .iter()
            .filter(|&&e| world.get::<OutpostNpc>(e).is_some())
            .filter_map(|&e| world.get::<Character>(e).map(|c| c.id))
            .collect()
    }
}

#[cfg(test)]
mod tests;
