// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Automatic item placement: the start item set and the supplies placed in
//! containers at round start, loot regeneration of one container, and the
//! "spawn into suitable containers" helper.
//!
//! Store purchases delivered as cargo: `cargo.rs` (`store.md` §5.6).
//!
//! Rules: docs/specs/initial-supplies.md (§3 submarine flags, §4 the
//! round-start run, §5 start items, §6 preferred-container data, §7 the
//! placement pass, §8 random numbers, §9 other entry points, §10 hooks).
//!
//! Design: [`SupplyLibrary`] holds the per-prefab data and the two prefab
//! lists ordered by numeric id; [`SupplySubs`] holds each loaded
//! submarine's flags, type and team. The passes run between ticks on the
//! ECS world and create items through the runtime spawner
//! ([`crate::sim::weapons::spawn::create_item`]) and the inventory
//! operations. Synced draws come from [`SyncedRng`], unsynced ones from
//! [`Unsynced`].

pub(crate) mod cargo;
pub use cargo::CargoDelivery;
pub(crate) mod placement;
pub(crate) mod start_items;
pub mod stock;
pub(crate) mod suitable;
mod transfer;

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::crew::StartItemSet;
use abyssal_content::jobs::Team;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::preferred::PreferredContainer;
use abyssal_core::random::{MtRandom, string_to_int};
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use crate::EntityId;
use crate::sim::info::SyncedRng;
use crate::sim::{EntityIndex, GameId, Simulation};

pub use placement::quality_weights;
pub(crate) use placement::{create as create_synced, item_loaded};
pub(crate) use start_items::CargoPoints;
pub use suitable::SuitableSpawn;

/// Submarine types the placer distinguishes (`submarine-format.md` §1.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubType {
    /// `Player` (also respawn shuttles and docked drones).
    Player,
    /// `Outpost`.
    Outpost,
    /// `OutpostModule`.
    OutpostModule,
    /// `Wreck`.
    Wreck,
    /// `BeaconStation`.
    BeaconStation,
    /// `AIControlled` (legacy `EnemySubmarine`).
    AiControlled,
    /// `Ruin`.
    Ruin,
}

impl SubType {
    /// Parses the `type` attribute (any case); unknown values are `Player`.
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "outpost" => Self::Outpost,
            "outpostmodule" => Self::OutpostModule,
            "wreck" => Self::Wreck,
            "beaconstation" => Self::BeaconStation,
            "aicontrolled" | "enemysubmarine" => Self::AiControlled,
            "ruin" => Self::Ruin,
            _ => Self::Player,
        }
    }
}

/// What the placer knows about one loaded submarine.
#[derive(Debug, Clone, PartialEq)]
pub struct SupplySub {
    /// Name (the start outpost's seed string, §4 step 5).
    pub name: String,
    /// Type.
    pub sub_type: SubType,
    /// Team: `Team1` for player subs, `FriendlyNpc` for outposts, `None`
    /// otherwise until a game mode assigns one.
    pub team: Team,
    /// `initialsuppliesspawned` (§3): set by the placer, saved with the sub.
    pub initial_supplies_spawned: bool,
    /// `ismanuallyoutfitted` (§3).
    pub manually_outfitted: bool,
    /// The submarine has a wreck AI (Thalamus); explosives are not placed
    /// in it (§7.5 step 2). Set by the level hook.
    pub wreck_ai: bool,
    /// The parent submarine of a linked (docked) sub.
    pub parent: Option<usize>,
}

/// Every loaded submarine's placer data, by submarine index.
#[derive(Resource, Debug, Clone, Default)]
pub struct SupplySubs(pub Vec<SupplySub>);

impl SupplySubs {
    /// The sub and everything docked to it, recursively (linked subs both
    /// ways), in submarine index order.
    pub fn connected(&self, sub: usize) -> Vec<usize> {
        let mut out = vec![sub];
        let mut i = 0;
        while i < out.len() {
            let s = out[i];
            for (k, other) in self.0.iter().enumerate() {
                let linked =
                    other.parent == Some(s) || self.0.get(s).and_then(|x| x.parent) == Some(k);
                if linked && !out.contains(&k) {
                    out.push(k);
                }
            }
            i += 1;
        }
        out.sort_unstable();
        out
    }
}

/// The placer's data of one item prefab.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SupplyPrefab {
    /// Identifier (original spelling).
    pub identifier: String,
    /// Display name, lower-cased (legacy cargo crate names).
    pub name: String,
    /// Prefab tags.
    pub tags: Vec<String>,
    /// Numeric id (`xml-reading.md` §4.8).
    pub uint_id: u32,
    /// `<PreferredContainer>` elements.
    pub preferred: Arc<Vec<PreferredContainer>>,
    /// `cargocontaineridentifier` (empty = no crate).
    pub cargo_container: String,
    /// `allowstealingcontaineditems`.
    pub allow_stealing_contained_items: bool,
    /// Has a `<Quality>` component.
    pub has_quality: bool,
    /// The `Condition` quality stat per level (max condition bonus).
    pub quality_condition: f32,
    /// Fabricator, deconstructor or planter (never a suitable container,
    /// §9.2).
    pub machine: bool,
    /// Height × scale.
    pub height: f32,
    /// Unscaled height (placement on a floor, §5.3: the original raises an
    /// item by half of this whatever its scale).
    pub sprite_height: f32,
}

/// Per-prefab placer data and the prefab lists of §7.2.
#[derive(Resource, Debug, Clone, Default)]
pub struct SupplyLibrary {
    /// Data by prefab index.
    pub prefabs: Vec<SupplyPrefab>,
    /// Container-first prefabs (§7.2), ascending numeric id.
    pub container_first: Vec<usize>,
    /// The other prefabs with elements, ascending numeric id.
    pub single: Vec<usize>,
    /// Lower-case identifier → prefab index.
    pub by_identifier: HashMap<String, usize>,
}

impl SupplyLibrary {
    /// Builds the library from the item prefabs (§6, §7.2).
    pub fn build(prefabs: &MapPrefabs) -> Self {
        let mut out = Self::default();
        for (i, p) in prefabs.items.iter().enumerate() {
            out.by_identifier
                .entry(p.identifier.to_lowercase())
                .or_insert(i);
            let machine = p.components.iter().any(|c| {
                ["fabricator", "deconstructor", "planter"]
                    .iter()
                    .any(|n| c.name.eq_ignore_ascii_case(n))
            });
            out.prefabs.push(SupplyPrefab {
                identifier: p.identifier.clone(),
                name: p.name.trim().to_lowercase(),
                tags: p.tags.clone(),
                uint_id: p.uint_id,
                preferred: Arc::new(p.supplies.preferred.clone()),
                cargo_container: p.supplies.cargo_container.clone(),
                allow_stealing_contained_items: p.supplies.allow_stealing_contained_items,
                has_quality: p.has_quality,
                quality_condition: p.quality_condition,
                machine,
                height: p.size[1] * p.scale,
                sprite_height: p.size[1],
            });
        }
        let mut with: Vec<usize> = (0..prefabs.items.len())
            .filter(|&i| !prefabs.items[i].supplies.preferred.is_empty())
            .collect();
        with.sort_by_key(|&i| (prefabs.items[i].uint_id, i));
        for i in with {
            let p = &prefabs.items[i];
            let wanted = p.supplies.has_container_child
                && prefabs
                    .items
                    .iter()
                    .any(|q| q.supplies.primary_names(&p.identifier, &p.tags));
            if wanted {
                out.container_first.push(i);
            } else {
                out.single.push(i);
            }
        }
        out
    }

    /// A prefab by identifier (letter case ignored).
    pub fn find(&self, identifier: &str) -> Option<usize> {
        self.by_identifier
            .get(&identifier.trim().to_lowercase())
            .copied()
    }
}

/// Where a placed item came from (§7.5 step 4.4; read by the taken-items
/// filter §7.7 and, later, by stealing rules and saves).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacedOrigin {
    /// Spawned in a non-player outpost or submarine (copied from the
    /// container item).
    pub spawned_in_non_player: bool,
    /// Taking it counts as stealing unless false.
    pub allow_stealing: bool,
    /// Outpost module index (−1 outside generated outposts).
    pub module_index: i32,
    /// Index of the container item among the items of its submarine with
    /// the same module index (−1 if absent).
    pub container_index: i32,
}

/// The items a generated outpost was built with (§7.5 step 4.4).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutpostModules {
    /// Submarine index of the outpost.
    pub sub: usize,
    /// Taking things there is no theft.
    pub allow_stealing: bool,
    /// The module each item came with.
    pub modules: HashMap<EntityId, usize>,
}

/// The generated outposts of the level.
#[derive(Resource, Debug, Clone, Default)]
pub struct OutpostItems(pub Vec<OutpostModules>);

/// The game mode facts the element filters need (§6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SupplyMode {
    /// A campaign (single- or multiplayer).
    pub campaign: bool,
    /// A PvP mode.
    pub pvp: bool,
    /// The game mode preset's single-player flag (§1.2): multiplayer-only
    /// start items are skipped.
    pub single_player: bool,
}

/// An outpost item the players took (§7.7; `takenitems` of the location).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenItem {
    /// Prefab identifier.
    pub identifier: String,
    /// The item's entity id when it was taken.
    pub original_id: u16,
    /// Original container index.
    pub container_index: i32,
    /// Original module index.
    pub module_index: i32,
}

impl TakenItem {
    /// Parses one `identifier;originalid;containerindex;moduleindex`
    /// record of the `takenitems` save attribute (§7.7).
    pub fn parse(record: &str) -> Option<Self> {
        let mut it = record.split(';');
        let identifier = it.next()?.trim().to_owned();
        let original_id = it.next()?.trim().parse().ok()?;
        let container_index = it.next()?.trim().parse().ok()?;
        let module_index = it.next()?.trim().parse().ok()?;
        Some(Self {
            identifier,
            original_id,
            container_index,
            module_index,
        })
    }
}

/// The loaded level, as far as the placer needs it (hook for the level
/// spec; `None` = no level, e.g. the sub editor's test mode).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SupplyLevel {
    /// Level difficulty 0…100.
    pub difficulty: f32,
    /// The biome's actual max difficulty (0…100).
    pub biome_max_difficulty: f32,
    /// The level type is `Outpost`.
    pub outpost_level: bool,
    /// The start outpost's submarine index.
    pub start_outpost: Option<usize>,
    /// The start outpost's name: the start location's display name in the
    /// active language (§4 step 5; user decision §16.2).
    pub start_outpost_name: String,
    /// The start location's outpost team is the friendly NPC team (no
    /// quality bonus, §7.6).
    pub friendly_outpost: bool,
    /// The start location's taken items, if it has a list (§7.7).
    pub taken_items: Option<Vec<TakenItem>>,
}

/// One placement pass's game facts.
#[derive(Debug, Clone, Copy)]
pub struct PassContext<'a> {
    /// Game mode.
    pub mode: SupplyMode,
    /// Level, if one is loaded.
    pub level: Option<&'a SupplyLevel>,
}

impl PassContext<'_> {
    /// The level difficulty the filters use: 0 without a level (§6.2).
    pub fn difficulty(&self) -> f32 {
        self.level.map_or(0.0, |l| l.difficulty)
    }

    /// An element is skipped without draws (§6.2).
    pub fn filtered(&self, p: &PreferredContainer) -> bool {
        let d = self.difficulty();
        (p.campaign_only && !self.mode.campaign)
            || (p.not_campaign && self.mode.campaign)
            || (p.not_pvp && self.mode.pvp)
            || d < p.min_level_difficulty
            || d > p.max_level_difficulty
            || p.spawn_probability <= 0.0
            || (p.max_amount <= 0 && p.amount <= 0)
    }
}

/// Inputs of the round-start run (§4).
#[derive(Debug, Clone, Default)]
pub struct RoundStart {
    /// This machine is a multiplayer client (the placer does nothing).
    pub client: bool,
    /// Game mode.
    pub mode: SupplyMode,
    /// The loaded level.
    pub level: Option<SupplyLevel>,
    /// `MainSubs`: the main sub, then the second team's in PvP.
    pub main_subs: [Option<usize>; 2],
    /// Entries in the session's owned-submarine list (1 outside campaigns).
    pub owned_submarines: usize,
    /// Requested start item set (campaign setting; `None` outside
    /// campaigns).
    pub start_item_set: Option<String>,
    /// The default set (`normal` unless changed by the `startitems`
    /// console command).
    pub default_start_item_set: String,
    /// The `StartItems` sets of the enabled packages.
    pub start_item_sets: Arc<Vec<StartItemSet>>,
}

impl RoundStart {
    /// The sub editor's test mode on submarine `sub` (§1.2): single
    /// player, no campaign, no level, default set `normal`.
    pub fn test_mode(sub: usize, sets: Arc<Vec<StartItemSet>>) -> Self {
        Self {
            mode: SupplyMode {
                single_player: true,
                ..SupplyMode::default()
            },
            main_subs: [Some(sub), None],
            owned_submarines: 1,
            default_start_item_set: "normal".to_owned(),
            start_item_sets: sets,
            ..Self::default()
        }
    }
}

/// What a round-start run did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SupplyReport {
    /// Items of the start item sets (crates included), creation order.
    pub start_items: Vec<EntityId>,
    /// Items placed by each pass: the submarines of the pass and the items
    /// in creation order.
    pub passes: Vec<(Vec<usize>, Vec<EntityId>)>,
}

impl SupplyReport {
    /// Every item placed by the passes.
    pub fn placed(&self) -> impl Iterator<Item = EntityId> + '_ {
        self.passes
            .iter()
            .flat_map(|(_, items)| items.iter().copied())
    }
}

/// Builds the placer resources from the loaded submarines.
pub fn build(world: &mut World, records: &crate::World, prefabs: &MapPrefabs) {
    world.insert_resource(SupplyLibrary::build(prefabs));
    let subs = records
        .submarines
        .iter()
        .map(|s| {
            let sub_type = SubType::parse(&s.sub_type);
            SupplySub {
                name: s.name.clone(),
                sub_type,
                team: match sub_type {
                    SubType::Player => Team::Team1,
                    SubType::Outpost | SubType::OutpostModule => Team::FriendlyNpc,
                    _ => Team::None,
                },
                initial_supplies_spawned: s.initial_supplies_spawned,
                manually_outfitted: s.manually_outfitted,
                wreck_ai: false,
                parent: s.parent,
            }
        })
        .collect();
    world.insert_resource(SupplySubs(subs));
    world.insert_resource(CargoPoints::build(records));
}

/// The game id of an entity.
fn gid(world: &World, e: Entity) -> Option<EntityId> {
    world.get::<GameId>(e).map(|g| g.0)
}

/// The entity of a game id.
fn entity(world: &World, id: EntityId) -> Option<Entity> {
    world.get_resource::<EntityIndex>()?.get(id)
}

/// The round-start run (§4).
pub fn round_start(world: &mut World, start: &RoundStart) -> SupplyReport {
    let mut report = SupplyReport::default();
    if start.client || !world.contains_resource::<SupplySubs>() {
        return report;
    }
    let ctx = PassContext {
        mode: start.mode,
        level: start.level.as_ref(),
    };
    // Step 2: in a campaign with two or more owned subs, no player sub is
    // filled.
    let start_items_given = start.owned_submarines > 1;
    if !start_items_given {
        for sub in start.main_subs.iter().flatten().copied() {
            let Some(info) = world.resource::<SupplySubs>().0.get(sub).cloned() else {
                continue;
            };
            if info.initial_supplies_spawned
                || info.manually_outfitted
                || info.sub_type != SubType::Player
            {
                continue;
            }
            let items = start_items::spawn_start_items(world, sub, start);
            report.start_items.extend(items);
            let group: Vec<usize> = {
                let subs = world.resource::<SupplySubs>();
                subs.connected(sub)
                    .into_iter()
                    .filter(|&s| subs.0.get(s).is_some_and(|x| x.team == info.team))
                    .collect()
            };
            let placed = placement::pass(world, &group, None, 0.0, &ctx);
            report.passes.push((group.clone(), placed));
            let mut subs = world.resource_mut::<SupplySubs>();
            for s in group {
                if let Some(x) = subs.0.get_mut(s) {
                    x.initial_supplies_spawned = true;
                }
            }
            // Low-fuel flag refresh: hook (campaign-setup.md low-fuel
            // warning).
        }
    }
    // Step 4: wrecks, beacons, pirates and ruins, every load.
    let count = world.resource::<SupplySubs>().0.len();
    for sub in 0..count {
        let info = world.resource::<SupplySubs>().0[sub].clone();
        if matches!(
            info.sub_type,
            SubType::Player | SubType::Outpost | SubType::OutpostModule
        ) || info.initial_supplies_spawned
        {
            continue;
        }
        let placed = placement::pass(world, &[sub], None, 0.0, &ctx);
        report.passes.push((vec![sub], placed));
        world.resource_mut::<SupplySubs>().0[sub].initial_supplies_spawned = true;
    }
    // Step 5: the start outpost of an outpost level, reseeded from its
    // name.
    if let Some(level) = &start.level
        && level.outpost_level
        && let Some(outpost) = level.start_outpost
        && world
            .resource::<SupplySubs>()
            .0
            .get(outpost)
            .is_some_and(|s| !s.initial_supplies_spawned)
    {
        reseed_synced(world, string_to_int(&level.start_outpost_name));
        let placed = placement::pass(world, &[outpost], None, 0.0, &ctx);
        report.passes.push((vec![outpost], placed));
        world.resource_mut::<SupplySubs>().0[outpost].initial_supplies_spawned = true;
    }
    report
}

/// `SetSyncedSeed` on the synced stream (`random.md` §3.1). A seed the
/// original cannot use (`int.MinValue`) is reported and ignored.
pub fn reseed_synced(world: &mut World, seed: i32) {
    match MtRandom::new(seed) {
        Ok(rng) => world.insert_resource(SyncedRng(rng)),
        Err(e) => tracing::error!("supplies: {e}"),
    }
}

/// [`Simulation::regenerate_loot`] inside a system.
pub(crate) fn regenerate(
    world: &mut World,
    container: EntityId,
    index: usize,
    skip_probability: f32,
    mode: SupplyMode,
    level: Option<&SupplyLevel>,
) -> Vec<EntityId> {
    let Some(inv) = world
        .get_resource::<crate::sim::inventory::Inventories>()
        .and_then(|s| s.owned_by(container).get(index).copied())
    else {
        return Vec::new();
    };
    let Some(sub) =
        entity(world, container).and_then(|e| world.get::<crate::sim::SubIndex>(e).map(|s| s.0))
    else {
        return Vec::new();
    };
    let ctx = PassContext { mode, level };
    placement::pass(
        world,
        &[sub],
        Some((container, inv)),
        skip_probability,
        &ctx,
    )
}

impl Simulation {
    /// The round-start run of the automatic item placer
    /// (`initial-supplies.md` §4): start items and supplies for player
    /// subs not yet supplied, supplies for wrecks, beacons, pirates and
    /// ruins, and the start outpost.
    pub fn place_initial_supplies(&mut self, start: &RoundStart) -> SupplyReport {
        let started = std::time::Instant::now();
        let report = round_start(self.world_mut(), start);
        log_report(self.world(), &report);
        tracing::info!(
            "supplies placed in {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
        report
    }

    /// Tells the placer which module an outpost's own items belong to;
    /// before [`Self::place_initial_supplies`].
    pub fn set_outpost_items(&mut self, outposts: Vec<OutpostModules>) {
        self.world_mut().insert_resource(OutpostItems(outposts));
    }

    /// One placement pass over `subs` (§7) with a skip probability.
    pub fn place_supplies(
        &mut self,
        subs: &[usize],
        skip_probability: f32,
        mode: SupplyMode,
        level: Option<&SupplyLevel>,
    ) -> Vec<EntityId> {
        let ctx = PassContext { mode, level };
        placement::pass(self.world_mut(), subs, None, skip_probability, &ctx)
    }

    /// Regenerates the loot of the `index`-th container of `container`
    /// (§9.1: respawn shuttle containers with skip probability 0, the
    /// `scavenger` talent with 0.7). Empty for unknown containers.
    pub fn regenerate_loot(
        &mut self,
        container: EntityId,
        index: usize,
        skip_probability: f32,
        mode: SupplyMode,
        level: Option<&SupplyLevel>,
    ) -> Vec<EntityId> {
        regenerate(
            self.world_mut(),
            container,
            index,
            skip_probability,
            mode,
            level,
        )
    }

    /// Spawns `amount` of a prefab into suitable containers of a submarine
    /// and its connected subs (§9.2). Returns what was placed and how many
    /// are left for cargo delivery (hook).
    pub fn spawn_in_suitable_containers(
        &mut self,
        request: &SuitableSpawn,
    ) -> (Vec<EntityId>, i32) {
        suitable::spawn(self.world_mut(), request)
    }

    /// The placer's view of the loaded submarines (flags for saves, §3).
    pub fn supply_subs(&self) -> Option<&SupplySubs> {
        self.world().get_resource::<SupplySubs>()
    }

    /// `initialsuppliesspawned` of a submarine as the placer left it; the
    /// save writer must write this value (§3).
    pub fn initial_supplies_spawned(&self, sub: usize) -> bool {
        self.supply_subs()
            .and_then(|s| s.0.get(sub))
            .is_some_and(|s| s.initial_supplies_spawned)
    }

    /// Marks a submarine as having a wreck AI (level hook, §7.5 step 2).
    pub fn set_wreck_ai(&mut self, sub: usize, wreck_ai: bool) {
        if let Some(mut subs) = self.world_mut().get_resource_mut::<SupplySubs>()
            && let Some(s) = subs.0.get_mut(sub)
        {
            s.wreck_ai = wreck_ai;
        }
    }

    /// Sets a submarine's team (game mode hook; the round-start group of
    /// §4 step 3.2 compares teams).
    pub fn set_supply_team(&mut self, sub: usize, team: Team) {
        if let Some(mut subs) = self.world_mut().get_resource_mut::<SupplySubs>()
            && let Some(s) = subs.0.get_mut(sub)
        {
            s.team = team;
        }
    }

    /// Reseeds the synced stream (`random.md` §3.1): test harnesses and
    /// `play --supplies-seed`.
    pub fn reseed_synced(&mut self, seed: i32) {
        reseed_synced(self.world_mut(), seed);
    }
}

/// The debug log of the placer (`autoitemplacerdebug`, §7.7 step 1):
/// each distinct prefab × count per pass, at debug level; a summary at
/// info level.
fn log_report(world: &World, report: &SupplyReport) {
    let lib = world.get_resource::<SupplyLibrary>();
    let name = |id: EntityId| -> String {
        entity(world, id)
            .and_then(|e| world.get::<crate::sim::ItemRef>(e))
            .and_then(|r| lib.and_then(|l| l.prefabs.get(r.prefab)))
            .map_or_else(|| "?".to_owned(), |p| p.identifier.clone())
    };
    for (subs, items) in &report.passes {
        let mut counts: Vec<(String, usize)> = Vec::new();
        for &id in items {
            let n = name(id);
            match counts.iter_mut().find(|(k, _)| *k == n) {
                Some((_, c)) => *c += 1,
                None => counts.push((n, 1)),
            }
        }
        for (n, c) in &counts {
            tracing::debug!("supplies {subs:?}: {n} x{c}");
        }
    }
    tracing::info!(
        "supplies: {} start item(s), {} placed item(s) in {} pass(es)",
        report.start_items.len(),
        report.placed().count(),
        report.passes.len()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sub_types_and_connections() {
        assert_eq!(SubType::parse("EnemySubmarine"), SubType::AiControlled);
        assert_eq!(SubType::parse("wreck"), SubType::Wreck);
        assert_eq!(SubType::parse("whatever"), SubType::Player);
        let sub = |parent| SupplySub {
            name: String::new(),
            sub_type: SubType::Player,
            team: Team::Team1,
            initial_supplies_spawned: false,
            manually_outfitted: false,
            wreck_ai: false,
            parent,
        };
        let subs = SupplySubs(vec![sub(None), sub(Some(0)), sub(Some(1)), sub(None)]);
        assert_eq!(subs.connected(0), [0, 1, 2]);
        assert_eq!(subs.connected(2), [0, 1, 2]);
        assert_eq!(subs.connected(3), [3]);
    }

    #[test]
    fn taken_item_records() {
        assert_eq!(
            TakenItem::parse("revolver;512;3;-1"),
            Some(TakenItem {
                identifier: "revolver".into(),
                original_id: 512,
                container_index: 3,
                module_index: -1,
            })
        );
        assert_eq!(TakenItem::parse("x;1;2"), None);
    }

    #[test]
    fn filters() {
        let p = |xml: &str| {
            PreferredContainer::parse(&abyssal_xml::Document::parse(xml).unwrap().root).unwrap()
        };
        let none = PassContext {
            mode: SupplyMode::default(),
            level: None,
        };
        let campaign = PassContext {
            mode: SupplyMode {
                campaign: true,
                ..SupplyMode::default()
            },
            level: None,
        };
        let pvp = PassContext {
            mode: SupplyMode {
                pvp: true,
                ..SupplyMode::default()
            },
            level: None,
        };
        let a = p(r#"<P primary="a" amount="1" campaignonly="true"/>"#);
        assert!(none.filtered(&a) && !campaign.filtered(&a));
        let b = p(r#"<P primary="a" amount="1" notcampaign="true"/>"#);
        assert!(!none.filtered(&b) && campaign.filtered(&b));
        let c = p(r#"<P primary="a" amount="1" notpvp="true"/>"#);
        assert!(!none.filtered(&c) && pvp.filtered(&c));
        // Difficulty bounds are inclusive; no level counts as 0.
        let d = p(r#"<P primary="a" amount="1" minleveldifficulty="0" maxleveldifficulty="35"/>"#);
        assert!(!none.filtered(&d));
        let level = |difficulty| SupplyLevel {
            difficulty,
            ..SupplyLevel::default()
        };
        fn at(l: &SupplyLevel) -> PassContext<'_> {
            PassContext {
                mode: SupplyMode::default(),
                level: Some(l),
            }
        }
        assert!(!at(&level(35.0)).filtered(&d));
        assert!(at(&level(35.5)).filtered(&d));
        let e = p(r#"<P primary="a" amount="1" minleveldifficulty="10"/>"#);
        assert!(none.filtered(&e) && !at(&level(10.0)).filtered(&e));
        // Zero probability or no amount: skipped.
        assert!(none.filtered(&p(r#"<P primary="a" spawnprobability="0" amount="1"/>"#)));
        assert!(none.filtered(&p(
            r#"<P primary="a" spawnprobability="0.5" amount="0" maxamount="0" minamount="0"/>"#
        )));
    }
}
