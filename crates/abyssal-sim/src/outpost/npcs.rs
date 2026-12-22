// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The outpost NPC prefab list: which human prefabs an outpost would
//! spawn, in order. Creating and spawning the characters (infos, items,
//! AI) is not implemented yet.
//!
//! Rules: `docs/specs/outpost-generation.md` §18.2 steps 1–3.

use std::sync::Arc;

use abyssal_content::outposts::modules::id_eq;
use abyssal_content::outposts::npcs::{FactionType, HumanPrefab, NpcSets};
use abyssal_content::outposts::params::OutpostGenerationParams;
use abyssal_core::random::{GameRng, random_index};

use super::OutpostLocation;
use crate::Submarine;
use crate::entities::EntityKind;

/// §18.2 step 3 (after the caller's reseed of step 2): picks one NPC
/// collection (one draw when there is any) and returns its prefabs in
/// collection order, filtered by faction, resolution and required spawn
/// point tags. Unresolved entries are reported in `errors`.
pub fn npc_prefabs(
    rng: &mut impl GameRng,
    params: &OutpostGenerationParams,
    sets: &NpcSets,
    location: Option<&OutpostLocation>,
    outpost: &Submarine,
    errors: &mut Vec<String>,
) -> Vec<Arc<HumanPrefab>> {
    let Some(k) = random_index(rng, params.npc_collections.len()) else {
        return Vec::new();
    };
    let primary = location.and_then(|l| l.primary_faction.as_deref());
    let secondary = location.and_then(|l| l.secondary_faction.as_deref());
    let is = |f: Option<&str>, want: &str| f.is_some_and(|f| id_eq(f, want));
    let tags: Vec<&str> = outpost
        .entities
        .iter()
        .filter_map(|e| match &e.kind {
            EntityKind::WayPoint(w) => Some(w.tags.iter().map(String::as_str)),
            _ => None,
        })
        .flatten()
        .collect();
    let mut out = Vec::new();
    for entry in &params.npc_collections[k] {
        if !entry.faction.is_empty() {
            let ok = match entry.faction_type {
                FactionType::Either => is(primary, &entry.faction) || is(secondary, &entry.faction),
                FactionType::Primary => is(primary, &entry.faction),
                FactionType::Secondary => is(secondary, &entry.faction),
            };
            if !ok {
                continue;
            }
        }
        let Some(prefab) = entry.resolve(sets) else {
            errors.push(format!("NPC {:?} not found", entry.npc));
            continue;
        };
        if prefab.require_spawn_point_tag
            && !prefab
                .spawn_point_tags
                .iter()
                .any(|t| tags.iter().any(|w| id_eq(w, t)))
        {
            continue;
        }
        out.push(prefab);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_core::random::MtRandom;
    use abyssal_xml::Document;

    #[test]
    fn collection_filters() {
        let sets = Document::parse(
            r#"<npcsets><npcset identifier="s">
              <npc identifier="clerk"/>
              <npc identifier="guard" requirespawnpointtag="true" spawnpointtags="armory"/>
            </npcset></npcsets>"#,
        )
        .unwrap();
        let mut npc_sets = NpcSets::default();
        npc_sets.add_file(&sets.root);
        let p = Document::parse(
            r#"<OutpostConfig identifier="p"><modulecount flag="airlock"/>
              <npcs>
                <npc from="s" identifier="clerk" faction="coalition"/>
                <npc from="s" identifier="clerk" faction="separatists" factiontype="Primary"/>
                <npc from="s" identifier="guard" spawnpriority="5"/>
                <npc from="s" identifier="missing"/>
                <npc identifier="inline" spawnpriority="1"/>
              </npcs></OutpostConfig>"#,
        )
        .unwrap();
        let params = OutpostGenerationParams::parse(&p.root, false, &mut Vec::new());
        let sub = Submarine {
            id: crate::EntityId(65_532),
            name: String::new(),
            sub_type: "Outpost".into(),
            game_version: [0; 4],
            entities: Vec::new(),
            position: [0.0; 2],
            issues: Vec::new(),
            parent: None,
            containers: Default::default(),
            initial_supplies_spawned: false,
            manually_outfitted: false,
            hull_decals: Vec::new(),
            docked_at_load: None,
            left_here: false,
            id_offset: 0,
            context: Default::default(),
        };
        let loc = OutpostLocation {
            primary_faction: Some("coalition".into()),
            secondary_faction: Some("separatists".into()),
            ..OutpostLocation::default()
        };
        let mut rng = MtRandom::new(1).unwrap();
        let mut errors = Vec::new();
        let list = npc_prefabs(&mut rng, &params, &npc_sets, Some(&loc), &sub, &mut errors);
        let ids: Vec<&str> = list.iter().map(|p| p.identifier.as_str()).collect();
        // Sorted: guard (5), inline (1), then the priority-0 entries; the
        // guard needs an "armory" waypoint, the separatist clerk the
        // primary faction.
        assert_eq!(ids, vec!["inline", "clerk"]);
        assert_eq!(errors.len(), 1);
    }
}
