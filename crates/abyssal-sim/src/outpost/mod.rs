// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outpost (and alien ruin) generation from outpost modules: parameter
//! choice, the retry loop, module selection, loading the modules into one
//! outpost submarine record, and the pre-built fallback. Docking the
//! player sub and the spawn position search are in [`dock`].
//!
//! Rules: `docs/specs/outpost-generation.md` §3.2, §4, §5 (selection
//! §6–§9 in [`select`], build §10–§15 in `build` and `hallway`).

mod build;
pub mod dock;
pub mod extend;
pub mod geometry;
mod hallway;
pub mod npcs;
pub mod saved;
pub mod select;

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::outposts::OutpostContent;
use abyssal_content::outposts::modules::{LocationTypeRef, Sides, id_eq};
use abyssal_content::outposts::params::{LevelType, LocationType, OutpostGenerationParams};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_core::random::{GameRng, random_index};

use crate::entities::{EntityKind, MapEntity, Rect};
use crate::{EntityId, Submarine, World};
use build::{BuildError, Builder};
use geometry::BRect;
use select::{Attach, CountContext, Entries, Layout, PickContext, PlacedModule};

/// Retries of the module loop (§5).
pub const RETRIES: i32 = 6;

/// The location an outpost is generated for (campaign data; all optional).
#[derive(Debug, Clone, Default)]
pub struct OutpostLocation {
    /// Display name (the sub's display name, §5 step n).
    pub display_name: Option<String>,
    /// Primary faction identifier.
    pub primary_faction: Option<String>,
    /// Secondary faction identifier.
    pub secondary_faction: Option<String>,
    /// The location's level difficulty (or a forced difficulty).
    pub difficulty: Option<f32>,
    /// Critically irradiated (§4 step 1).
    pub critically_irradiated: bool,
}

/// Which pre-built outposts the players of a lobby can choose from (`net-pvp.md` §2.2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutpostChoice {
    /// The tags of the outposts the missions can be played in; none: any outpost.
    pub tags: Vec<String>,
    /// The name of the one that was chosen, or something else for a random one.
    pub selected: String,
}

/// One generation request (§4 inputs).
pub struct OutpostRequest<'a> {
    /// Outpost content.
    pub content: &'a OutpostContent,
    /// Map entity prefabs.
    pub prefabs: &'a MapPrefabs,
    /// The parameter set.
    pub params: Arc<OutpostGenerationParams>,
    /// The location type (absent for some callers).
    pub location_type: Option<Arc<LocationType>>,
    /// The location, if known.
    pub location: Option<OutpostLocation>,
    /// Only the first module count (connection-level entrances, §3.3).
    pub only_entrance: bool,
    /// The level's "allow invalid outpost" flag.
    pub allow_invalid: bool,
    /// Level height for the hidden position (`None` = no level).
    pub level_height: Option<f32>,
    /// The localized `UnspecifiedSubFileName` text (§14 step 1).
    pub unnamed_sub_name: String,
    /// Every faction identifier (faction layers, §14 step 6).
    pub factions: Vec<String>,
    /// What the lobby chose, in a round of missions that leave it a choice.
    pub choice: Option<OutpostChoice>,
}

/// A placed module of the outpost.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlacedModuleInfo {
    /// Module file name.
    pub file: String,
    /// Record index.
    pub index: usize,
    /// Previous module's record index.
    pub previous: Option<usize>,
    /// Own joining side.
    pub own_side: Sides,
    /// Real offset (§10.4, after overlap resolution).
    pub offset: [f32; 2],
    /// Number of the module's entities.
    pub entities: usize,
    /// Number of its hallway entities.
    pub hallway: usize,
    /// Sides where a module is joined.
    pub used_sides: Sides,
    /// The gap that joins it to the previous module.
    pub this_gap: Option<EntityId>,
    /// The previous module's gap at that place.
    pub previous_gap: Option<EntityId>,
    /// How far its entities were moved from where its file has them.
    pub moved: [f32; 2],
    /// Its walls, in file coordinates.
    pub walls: BRect,
    /// Its hulls, in file coordinates.
    pub hulls: BRect,
    /// Everything that can be seen of it, in file coordinates.
    pub visible: BRect,
    /// Its gaps, also those that were closed, with their file rects.
    pub gaps: Vec<(EntityId, Rect)>,
    /// What the player bought it as (Home & Harbor).
    pub category: String,
}

/// The result of [`generate`].
#[derive(Debug, Clone, Default)]
pub struct GeneratedOutpost {
    /// Index of the outpost in `World::submarines`.
    pub submarine: usize,
    /// The parameter set that was used.
    pub params: String,
    /// Placed modules (empty for a pre-built outpost).
    pub modules: Vec<PlacedModuleInfo>,
    /// Attempts made (§5).
    pub attempts: usize,
    /// The pre-built file used instead of modules.
    pub prebuilt: Option<String>,
    /// Errors and warnings.
    pub issues: Vec<String>,
    /// Module tags of the hulls (§10.2 step 6).
    pub module_tags: Vec<(EntityId, Vec<String>)>,
    /// Original module index of each item (§10.2 step 3, §15).
    pub module_index: HashMap<EntityId, usize>,
    /// Entities of each placed record (record order = `modules`), for the
    /// docking-port extension (§16.3).
    pub record_entities: Vec<Vec<EntityId>>,
    /// The element of each entity that came from a module file: the module
    /// (index into the content's) and the child of its root. A save writes
    /// the outpost from them. [`saved::OWN`] in place of a module: the
    /// saved outpost it was loaded from.
    pub elements: HashMap<EntityId, (u32, u32)>,
    /// The ids in the round of the gaps asked for ([`extend::Changes`]).
    pub gaps: Vec<(i64, EntityId)>,
    /// It is as a save had it ([`saved::load`]).
    pub loaded: bool,
}

/// Why no outpost could be made (the original throws; round start fails).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum OutpostError {
    /// No initial module for the initial flag (§5 step 2f).
    #[error("no modules with the flag \"{0}\" (no airlock modules)")]
    NoInitialModule(String),
    /// Two module files share a numeric id (§2.3).
    #[error("{0}")]
    DuplicateModuleId(String),
    /// No pre-built outpost to fall back to (§4.1 step 5).
    #[error("no suitable pre-built outpost")]
    NoPrebuilt,
    /// The pre-built outpost failed to load.
    #[error("loading the pre-built outpost failed: {0}")]
    Load(String),
}

/// The available modules for a parameter set, in §2.3 order (indices
/// into `content.modules`).
pub fn available_modules(content: &OutpostContent, params: &OutpostGenerationParams) -> Vec<usize> {
    content
        .modules
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            if params.is_ruin {
                m.info.has_flag("ruin")
                    || params
                        .module_counts
                        .iter()
                        .any(|c| m.info.has_flag(&c.flag))
            } else {
                !m.info.has_flag("ruin")
            }
        })
        .map(|(i, _)| i)
        .collect()
}

/// §3.2 step 4: the suitable parameter sets (prefab-sorted by numeric
/// id), from which the caller draws one with `GetRandom`.
pub fn suitable_params(
    content: &OutpostContent,
    game_mode: Option<&str>,
    level_type: Option<LevelType>,
    location_type: Option<&LocationType>,
) -> Vec<Arc<OutpostGenerationParams>> {
    let mut a: Vec<Arc<OutpostGenerationParams>> = content
        .params
        .iter()
        .filter(|p| p.allows_game_mode(game_mode))
        .cloned()
        .collect();
    a.sort_by_key(|p| p.numeric_id);
    let b: Vec<_> = a
        .iter()
        .filter(|p| p.level_type.is_none() || p.level_type == level_type)
        .cloned()
        .collect();
    let Some(t) = location_type else {
        return b;
    };
    let pick = |f: &dyn Fn(&OutpostGenerationParams) -> bool| -> Vec<_> {
        b.iter().filter(|p| f(p)).cloned().collect()
    };
    let c = pick(&|p| p.allows_location_type(&t.identifier));
    if !c.is_empty() {
        return c;
    }
    if let Some(alias) = &t.module_alias {
        let c = pick(&|p| p.allows_location_type(alias));
        if !c.is_empty() {
            return c;
        }
    }
    let c = pick(&|p| p.allowed_location_types.is_empty());
    if !c.is_empty() {
        return c;
    }
    tracing::error!(
        "no outpost generation parameters for the location type {}",
        t.identifier
    );
    a
}

/// §3.2 step 4 draw: `GetRandom` over the suitable sets (one draw when
/// non-empty).
pub fn choose_params(
    rng: &mut impl GameRng,
    suitable: &[Arc<OutpostGenerationParams>],
) -> Option<Arc<OutpostGenerationParams>> {
    random_index(rng, suitable.len()).map(|i| Arc::clone(&suitable[i]))
}

/// The hidden position of the next loaded sub (`submarine-format.md` §5
/// step 3) with the borders of §16.5.1.
fn next_hidden_position(
    world: &World,
    prefabs: &MapPrefabs,
    level_height: Option<f32>,
) -> [f32; 2] {
    let mut x = -50_000.0f32;
    let mut y = 10_000.0f32 + level_height.unwrap_or(0.0);
    for sub in &world.submarines {
        x = -x;
        y += dock::own_borders(sub, prefabs).h as f32 + 5_000.0;
    }
    [-x, y + 5_000.0]
}

/// §4: generates an outpost (or ruin) for the request, adding it to
/// `world`. Draws only from `rng` (the synced stream).
pub fn generate(
    world: &mut World,
    rng: &mut impl GameRng,
    req: &OutpostRequest<'_>,
) -> Result<GeneratedOutpost, OutpostError> {
    let mut params = Arc::clone(&req.params);
    let mut issues = Vec::new();
    // Step 1.
    if let Some(loc) = &req.location
        && loc.critically_irradiated
        && !params.replace_in_radiation.is_empty()
        && let Some(p) = req.content.params_by_id(&params.replace_in_radiation)
    {
        params = Arc::clone(p);
    }
    // Step 2.
    if params.outpost_tag.is_empty() && params.outpost_file_path.is_empty() {
        match generate_from_modules(world, rng, req, &params, &mut issues)? {
            Some(mut out) => {
                out.issues.splice(0..0, issues);
                return Ok(out);
            }
            None => issues.push("generating the outpost failed; trying a pre-built outpost".into()),
        }
    }
    // Step 3.
    let chosen = { req.choice.as_ref() }.and_then(|c| choose_for_mission(rng, req.content, c));
    let file = chosen
        .or_else(|| choose_prebuilt(rng, req.content, &params))
        .ok_or(OutpostError::NoPrebuilt)?;
    let file = &req.content.outposts[file];
    let first = world.submarines.len();
    let index = world
        .load_submarine(&file.root(), req.prefabs, [0.0; 2])
        .map_err(|e| OutpostError::Load(e.to_string()))?;
    crate::draw_wearables(world, first, req.prefabs, rng);
    world.submarines[index].sub_type = "Outpost".to_owned();
    apply_faction_layers(&mut world.submarines[index], req);
    Ok(GeneratedOutpost {
        submarine: index,
        params: params.identifier.clone(),
        prebuilt: Some(file.name.clone()),
        issues,
        ..GeneratedOutpost::default()
    })
}

/// §4.1: the outpost the players chose if it suits the missions, else one of those that do; `None`:
/// the parameters decide.
pub fn choose_for_mission(
    rng: &mut impl GameRng,
    content: &OutpostContent,
    choice: &OutpostChoice,
) -> Option<usize> {
    let suits = |i: &usize| choice.tags.iter().any(|t| content.outposts[*i].has_tag(t));
    let suitable: Vec<usize> = (0..content.outposts.len()).filter(suits).collect();
    let selected = { content.outposts.iter() }
        .position(|o| o.name.eq_ignore_ascii_case(&choice.selected))
        .filter(|i| suitable.is_empty() || suitable.contains(i));
    selected.or_else(|| random_index(rng, suitable.len()).map(|i| suitable[i]))
}

/// §4.1 without missions and server settings.
pub fn choose_prebuilt(
    rng: &mut impl GameRng,
    content: &OutpostContent,
    params: &OutpostGenerationParams,
) -> Option<usize> {
    let all: Vec<usize> = (0..content.outposts.len()).collect();
    let candidates: Vec<usize> = if params.outpost_tag.is_empty() {
        let fallback: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&i| content.outposts[i].has_tag("fallback"))
            .collect();
        if fallback.is_empty() {
            all.iter()
                .copied()
                .filter(|&i| content.outposts[i].outpost_tags.is_empty())
                .collect()
        } else {
            fallback
        }
    } else {
        let tagged: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&i| content.outposts[i].has_tag(&params.outpost_tag))
            .collect();
        if tagged.is_empty() {
            tracing::error!("no outpost with the tag {}", params.outpost_tag);
            all
        } else {
            tagged
        }
    };
    random_index(rng, candidates.len()).map(|i| candidates[i])
}

fn apply_faction_layers(sub: &mut Submarine, req: &OutpostRequest<'_>) {
    let primary = req
        .location
        .as_ref()
        .and_then(|l| l.primary_faction.as_deref());
    for faction in &req.factions {
        let enabled = primary.is_some_and(|p| id_eq(p, faction));
        for e in &mut sub.entities {
            if !e.layer.is_empty() && id_eq(&e.layer, faction) {
                e.disabled = !enabled;
            }
        }
    }
}

/// §3.1 step 8: hidden entity subcategories of the location type.
fn hide_subcategories(entities: &mut [MapEntity], req: &OutpostRequest<'_>) {
    let Some(lt) = &req.location_type else { return };
    if lt.hide_entity_subcategories.is_empty() {
        return;
    }
    for e in entities {
        if let EntityKind::Item(item) = &e.kind
            && let Some(p) = req.prefabs.items.get(item.prefab)
            && let Some((_, sub)) = p
                .attributes
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("subcategory"))
            && lt.hide_entity_subcategories.iter().any(|h| id_eq(h, sub))
        {
            e.disabled = true;
        }
    }
}

/// §5. `Ok(None)` = failure (the caller falls back to a pre-built outpost).
fn generate_from_modules(
    world: &mut World,
    rng: &mut impl GameRng,
    req: &OutpostRequest<'_>,
    params: &Arc<OutpostGenerationParams>,
    issues: &mut Vec<String>,
) -> Result<Option<GeneratedOutpost>, OutpostError> {
    let content = req.content;
    let available = available_modules(content, params);
    if available.is_empty() {
        return Ok(None);
    }
    if let Some(e) = &content.duplicate_module_id {
        return Err(OutpostError::DuplicateModuleId(e.clone()));
    }
    let lt = req.location_type.as_deref();
    let lt_ref: Option<LocationTypeRef<'_>> = lt.map(LocationType::module_ref);
    let ctx = PickContext {
        modules: &content.modules,
        location_type: lt_ref,
    };
    let loc = req.location.as_ref();
    let factions = loc.map(|l| {
        (
            l.primary_faction.as_deref().unwrap_or(""),
            l.secondary_faction.as_deref().unwrap_or(""),
        )
    });
    let count_ctx = CountContext {
        difficulty: loc.and_then(|l| l.difficulty),
        factions,
    };
    let mut remaining = RETRIES;
    let mut attempts = 0;
    let mut previous_built = false;
    while remaining > -1 {
        if previous_built {
            previous_built = false;
            if remaining <= 0 {
                break;
            }
        }
        attempts += 1;
        // b.
        let mut entries = Entries::new(params);
        let mut list: Vec<usize> = if entries.own == 0 {
            Vec::new()
        } else if req.only_entrance {
            vec![0]
        } else {
            select::select_module_counts(
                rng,
                params,
                &mut entries,
                &available,
                &ctx,
                &count_ctx,
                issues,
            )
        };
        // c.
        for e in list.clone() {
            let flag = entries.flag(e).to_owned();
            if id_eq(&flag, "none") {
                continue;
            }
            let n = list.iter().filter(|&&x| x == e).count();
            let avail: i64 = available
                .iter()
                .filter(|&&m| content.modules[m].info.has_flag(&flag))
                .map(|&m| i64::from(content.modules[m].info.max_count))
                .sum();
            let n64 = i64::try_from(n).unwrap_or(i64::MAX);
            if avail < n64 {
                issues.push(format!("not enough modules with the flag {flag}"));
                let mut excess = n64 - avail;
                list.retain(|&x| {
                    if x == e && excess > 0 {
                        excess -= 1;
                        false
                    } else {
                        true
                    }
                });
            }
        }
        // d.
        if list.is_empty() {
            issues.push("no modules to generate the outpost from".into());
            return Ok(None);
        }
        // e.
        let first = list.remove(0);
        let initial_flag = match entries.flag(first) {
            "" => "airlock".to_owned(),
            f => f.to_owned(),
        };
        // f.
        let initial = ctx
            .pick3(rng, &available, &initial_flag)
            .ok_or_else(|| OutpostError::NoInitialModule(initial_flag.clone()))?;
        // g.
        if remaining == 1 {
            let mut seen = Vec::new();
            list.retain(|&e| {
                if seen.contains(&e) {
                    false
                } else {
                    seen.push(e);
                    true
                }
            });
        }
        // h.
        let mut layout = Layout::default();
        layout.recs.push(PlacedModule {
            index: 0,
            module: initial,
            previous: None,
            own_side: Sides::NONE,
            used_sides: Sides::NONE,
            grid: [0.0; 2],
            fulfilled: vec![first],
        });
        layout.placed.push(0);
        // i.
        let (mut pending, mut edge): (Vec<usize>, Vec<usize>) = list
            .iter()
            .partition(|&&e| entries.list[e].side == Sides::NONE);
        if remaining == 1 && !edge.is_empty() {
            issues.push("dropping the edge modules on the last attempt".into());
            edge.clear();
        }
        // j, k.
        {
            let mut attach = Attach {
                rng: &mut *rng,
                ctx,
                entries: &entries,
                extend_below: params.is_ruin,
                allow_other_types: remaining == 1,
            };
            let mut avail = available.clone();
            attach.append_to(&mut layout, 0, &mut avail, &mut pending, true);
            attach.attach_edges(&mut layout, &mut edge, &available, issues);
        }
        // l.
        for &e in &edge {
            if !id_eq(entries.flag(e), "none") {
                issues.push(format!(
                    "edge module {} could not be placed",
                    entries.flag(e)
                ));
            }
        }
        // m.
        let left: Vec<usize> = pending
            .iter()
            .copied()
            .filter(|&e| !id_eq(entries.flag(e), "none"))
            .collect();
        if !left.is_empty() {
            let names: Vec<&str> = left.iter().map(|&e| entries.flag(e)).collect();
            if !req.allow_invalid {
                remaining -= 1;
                if remaining > 0 {
                    continue;
                }
                issues.push(format!(
                    "could not place every module ({}); using the incomplete layout",
                    names.join(", ")
                ));
            } else {
                issues.push(format!("modules not placed: {}", names.join(", ")));
            }
        }
        // n.
        match build_outpost(
            world,
            rng,
            req,
            params,
            &ctx,
            &available,
            &layout,
            &entries,
            remaining == RETRIES,
        ) {
            Ok(mut out) => {
                out.attempts = attempts;
                return Ok(Some(out));
            }
            Err(e) => {
                issues.push(e.to_string());
                remaining -= 1;
                previous_built = true;
            }
        }
    }
    issues.push("generating the outpost from modules failed".into());
    Ok(None)
}

/// §10–§14: builds and commits the outpost submarine.
#[allow(clippy::too_many_arguments)]
fn build_outpost(
    world: &mut World,
    rng: &mut impl GameRng,
    req: &OutpostRequest<'_>,
    params: &Arc<OutpostGenerationParams>,
    ctx: &PickContext<'_>,
    available: &[usize],
    layout: &Layout,
    entries: &Entries,
    first_attempt: bool,
) -> Result<GeneratedOutpost, BuildError> {
    let mut ids = world.ids.clone();
    let hidden = next_hidden_position(world, req.prefabs, req.level_height);
    let sub_id = ids
        .take_submarine()
        .map_err(|e| BuildError::Module("(outpost)".into(), e.to_string()))?;
    let offset = ids.next_offset();
    let mut b = Builder {
        prefabs: req.prefabs,
        modules: &req.content.modules,
        params,
        ctx: *ctx,
        available,
        offset,
        hidden,
        ids,
        entities: Vec::new(),
        meta: Vec::new(),
        by_id: HashMap::default(),
        mods: Vec::new(),
        issues: Vec::new(),
        hull_decals: Vec::new(),
        module_tags: Vec::new(),
        gap_hulls: HashMap::default(),
        module_index: HashMap::default(),
        max_moves: 2000,
        door_map: HashMap::default(),
        elements: HashMap::default(),
        wearables: 0,
    };
    let mut running = offset;
    for k in 0..layout.placed.len() {
        running = b.load_module(layout, entries, k, running)?;
    }
    b.draw_wearables(rng);
    if !b.resolve_overlaps(first_attempt && !params.is_ruin) {
        return Err(BuildError::Overlaps);
    }
    b.place_modules();
    b.build_hallways(rng);
    b.link_oxygen();
    if params.lock_unused_doors {
        b.lock_unused_doors();
    }
    if params.draw_behind_subs {
        b.draw_behind_subs();
    }
    b.align_ladders();
    b.fill_water(rng);
    let modules = b.placed_modules(&req.content.modules);
    let record_entities = b.record_entities();
    let mut entities = b.finish();
    hide_subcategories(&mut entities, req);
    let name = req
        .location
        .as_ref()
        .and_then(|l| l.display_name.clone())
        .unwrap_or_else(|| req.unnamed_sub_name.clone());
    let mut sub = Submarine {
        id: sub_id,
        name,
        sub_type: "Outpost".to_owned(),
        game_version: [0; 4],
        entities,
        position: [0.0; 2],
        issues: std::mem::take(&mut b.issues),
        parent: None,
        containers: Default::default(),
        initial_supplies_spawned: false,
        manually_outfitted: false,
        hull_decals: std::mem::take(&mut b.hull_decals),
        docked_at_load: None,
        left_here: false,
        id_offset: 0,
        context: Default::default(),
    };
    apply_faction_layers(&mut sub, req);
    world.ids = b.ids;
    world.submarines.push(sub);
    Ok(GeneratedOutpost {
        submarine: world.submarines.len() - 1,
        params: params.identifier.clone(),
        modules,
        attempts: 0,
        prebuilt: None,
        issues: Vec::new(),
        module_tags: b.module_tags,
        module_index: b.module_index,
        record_entities,
        elements: b.elements,
        gaps: Vec::new(),
        loaded: false,
    })
}

#[cfg(test)]
mod tests;
