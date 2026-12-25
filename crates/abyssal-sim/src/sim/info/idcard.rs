// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! ID cards: the component's data, initialising a card for its owner,
//! spawn point tags and the access rule.
//! Rules: docs/specs/character-info.md §9.

use abyssal_content::jobs::Team;
use abyssal_xml::{Element, color, values};
use bevy_ecs::prelude::{Component, Entity, World};

use super::{Crew, Info, SpawnPoint, SubAccess, game_id};
use crate::sim::inventory::{Inventories, Placement, Placements};
use crate::sim::{EntityIndex, SubIndex};

/// The `<IdCard>` component of an item instance (§9.1).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct IdCard {
    /// `TeamID`.
    pub team: Team,
    /// `SubmarineSpecificID` (0 = not bound).
    pub submarine_specific_id: i32,
    /// `RestrictToSpecificSubmarine` (default true).
    pub restrict_to_specific_submarine: bool,
    /// `OwnerTags` (head preset tags).
    pub owner_tags: Vec<String>,
    /// `Description`.
    pub description: String,
    /// `OwnerName`.
    pub owner_name: String,
    /// `OwnerJobId`.
    pub owner_job_id: String,
    /// `OwnerHairIndex`, `OwnerBeardIndex`, `OwnerMoustacheIndex`,
    /// `OwnerFaceAttachmentIndex` (−1 = unset).
    pub owner_indices: [i32; 4],
    /// `OwnerHairColor`, `OwnerFacialHairColor`, `OwnerSkinColor`.
    pub owner_colors: [[u8; 4]; 3],
    /// `OwnerSheetIndex`.
    pub owner_sheet_index: [f32; 2],
}

impl Default for IdCard {
    fn default() -> Self {
        Self {
            team: Team::None,
            submarine_specific_id: 0,
            restrict_to_specific_submarine: true,
            owner_tags: Vec::new(),
            description: String::new(),
            owner_name: String::new(),
            owner_job_id: String::new(),
            owner_indices: [-1; 4],
            owner_colors: [[255; 4]; 3],
            owner_sheet_index: [0.0; 2],
        }
    }
}

impl IdCard {
    /// The prefab's values (defaults where missing).
    pub fn from_element(el: &Element) -> Self {
        let mut c = Self::default();
        c.overlay(el);
        c
    }

    /// Applies the properties written on an element (saved instance data
    /// replaces the prefab's).
    pub fn overlay(&mut self, el: &Element) {
        let int = |name: &str| el.attr(name).and_then(|v| values::parse_i32(v).ok());
        if let Some(t) = el.attr("teamid").and_then(Team::parse) {
            self.team = t;
        }
        if let Some(v) = int("submarinespecificid") {
            self.submarine_specific_id = v;
        }
        if let Some(v) = el.attr("restricttospecificsubmarine") {
            self.restrict_to_specific_submarine = values::parse_serialized_bool(v);
        }
        if let Some(v) = el.attr("ownertags") {
            self.owner_tags = values::identifier_list(v).map(str::to_owned).collect();
        }
        if let Some(v) = el.attr("description") {
            self.description = v.to_owned();
        }
        if let Some(v) = el.attr("ownername") {
            self.owner_name = v.to_owned();
        }
        // A localized owner name sets the name to the text key (texts are
        // the client's; the key stands in).
        if let Some(v) = el
            .attr("ownernamelocalized")
            .filter(|v| !v.trim().is_empty())
        {
            self.owner_name = v.to_owned();
        }
        if let Some(v) = el.attr("ownerjobid") {
            self.owner_job_id = v.trim().to_owned();
        }
        for (i, name) in [
            "ownerhairindex",
            "ownerbeardindex",
            "ownermoustacheindex",
            "ownerfaceattachmentindex",
        ]
        .iter()
        .enumerate()
        {
            if let Some(v) = int(name) {
                self.owner_indices[i] = v;
            }
        }
        for (i, name) in ["ownerhaircolor", "ownerfacialhaircolor", "ownerskincolor"]
            .iter()
            .enumerate()
        {
            if let Some(v) = el.attr(name) {
                self.owner_colors[i] = color::parse_color_or_white(v);
            }
        }
        if let Some(v) = el
            .attr("ownersheetindex")
            .and_then(|v| values::parse_vec2(v).ok())
        {
            self.owner_sheet_index = v;
        }
    }
}

/// Adds an instance tag to an item (identifiers: ignoring case, no
/// duplicates).
pub fn add_tag(world: &mut World, item: Entity, tag: &str) {
    let Some(id) = game_id(world, item) else {
        return;
    };
    let prefab_tags = tags(world, item);
    let Some(mut placements) = world.get_resource_mut::<Placements>() else {
        return;
    };
    let p = placements.0.entry(id).or_insert_with(|| Placement {
        scale: 1.0,
        flipped: [false; 2],
        rotation: 0.0,
        tags: prefab_tags,
    });
    if !p.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
        p.tags.push(tag.to_owned());
    }
}

/// The instance tags of an item (the prefab's until changed).
pub fn tags(world: &World, item: Entity) -> Vec<String> {
    let Some(id) = game_id(world, item) else {
        return Vec::new();
    };
    if let Some(p) = world
        .get_resource::<Placements>()
        .and_then(|p| p.0.get(&id))
    {
        return p.tags.clone();
    }
    world
        .get::<crate::sim::ItemRef>(item)
        .and_then(|r| {
            world
                .get_resource::<crate::sim::inventory::InventoryDefs>()?
                .0
                .get(r.prefab)
                .map(|d| d.tags.clone())
        })
        .unwrap_or_default()
}

fn spawn_point_tags(world: &mut World, item: Entity, point: &SpawnPoint, team: Team, pvp: bool) {
    for t in &point.id_card_tags {
        add_tag(world, item, t);
    }
    if pvp {
        add_tag(world, item, &format!("id_{}", team.name().to_lowercase()));
    }
}

/// Initialises a card for its owner (§9.2).
pub fn init_card(world: &mut World, item: Entity, character: Entity, point: Option<&SpawnPoint>) {
    let info = world.get::<Info>(character).map(|i| i.0.clone());
    let name = info
        .as_ref()
        .map_or_else(String::new, |i| i.display_name().to_owned());
    add_tag(world, item, &format!("name:{name}"));
    let Some(info) = info else { return };
    let pvp = world.resource::<Crew>().pvp;
    if let Some(p) = point {
        spawn_point_tags(world, item, p, info.team, pvp);
        if !p.id_card_desc.trim().is_empty()
            && let Some(mut card) = world.get_mut::<IdCard>(item)
        {
            card.description = p.id_card_desc.clone();
        }
    }
    let job = info
        .job
        .as_ref()
        .map_or_else(String::new, |j| j.identifier().to_owned());
    if info.head.is_some() {
        add_tag(world, item, &format!("jobid:{job}"));
    }
    let Some(mut card) = world.get_mut::<IdCard>(item) else {
        return;
    };
    card.team = info.team;
    let Some(head) = &info.head else { return };
    card.owner_name = info.name.clone();
    card.owner_job_id = job;
    card.owner_tags = head.tags.clone();
    card.owner_indices = head.list_indices;
    card.owner_colors = [
        head.choice.hair_color,
        head.choice.facial_hair_color,
        head.choice.skin_color,
    ];
    card.owner_sheet_index = head.sheet_index;
}

/// The ID cards in a character's inventory.
pub fn cards_of(world: &World, character: Entity) -> Vec<Entity> {
    let Some(id) = game_id(world, character) else {
        return Vec::new();
    };
    let (Some(store), Some(index)) = (
        world.get_resource::<Inventories>(),
        world.get_resource::<EntityIndex>(),
    ) else {
        return Vec::new();
    };
    let Some(inv) = store.character_inventory(id).and_then(|i| store.get(i)) else {
        return Vec::new();
    };
    inv.all_items()
        .into_iter()
        .filter_map(|i| index.get(i))
        .filter(|&e| world.get::<IdCard>(e).is_some())
        .collect()
}

/// Matches original behaviour: the name of a masked character without a
/// worn card (`character-info.md` §6).
const NOBODY: &str = "???";

/// The name a character with a hidden face goes by: the owner of the worn
/// ID card, whoever that is.
pub fn disguise(world: &World, character: Entity) -> Option<String> {
    if !crate::sim::presentation::face_hidden(world, character) {
        return None;
    }
    let card = (|| {
        let id = world.get::<crate::sim::GameId>(character)?.0;
        let store = world.get_resource::<Inventories>()?;
        let inv = store.get(store.character_inventory(id)?)?;
        let card = inv
            .slots
            .iter()
            .enumerate()
            .find(|(k, _)| {
                inv.slot_type(*k) == Some(abyssal_content::prefabs::inventory::slot::CARD)
            })
            .and_then(|(_, s)| s.first())?;
        let card = world.get_resource::<EntityIndex>()?.get(*card)?;
        Some(world.get::<IdCard>(card)?.owner_name.clone())
    })();
    Some(card.unwrap_or_else(|| NOBODY.to_owned()))
}

/// Adds a spawn point's tags to the character's own cards (§9.2: only
/// cards whose owner name equals the character's name).
pub fn add_spawn_point_tags(world: &mut World, character: Entity, point: &SpawnPoint) {
    let Some(info) = world.get::<Info>(character).map(|i| i.0.clone()) else {
        return;
    };
    let crew = world.resource::<Crew>();
    let (pvp, everybody) = (crew.pvp, crew.card_tags.clone());
    for card in cards_of(world, character) {
        let own = world
            .get::<IdCard>(card)
            .is_some_and(|c| c.owner_name == info.name);
        if own {
            spawn_point_tags(world, card, point, info.team, pvp);
            for tag in &everybody {
                add_tag(world, card, tag);
            }
            crate::sim::net::properties::note_tags(world, card);
        }
    }
}

/// The ID card check for a card matching a required-item rule of `asker`
/// (§9.3). `rule_ids` are the rule's identifiers.
pub fn card_access(world: &World, card: Entity, asker: Entity, rule_ids: &[String]) -> bool {
    let Some(sub) = world.get::<SubIndex>(asker).map(|s| s.0) else {
        return true;
    };
    let Some(s) = world
        .get_resource::<SubAccess>()
        .and_then(|a| a.0.get(sub).cloned())
    else {
        return true;
    };
    let c = world.get::<IdCard>(card).cloned().unwrap_or_default();
    let pvp = world.get_resource::<Crew>().is_some_and(|c| c.pvp);
    access_rule(&s, &c, rule_ids, pvp)
}

/// The access rule itself (§9.3 steps 1–5).
pub fn access_rule(sub: &super::SubInfo, card: &IdCard, rule_ids: &[String], pvp: bool) -> bool {
    if sub.respawn_shuttle {
        return true;
    }
    if sub.require_specific_cards && card.submarine_specific_id != sub.specific_id {
        return false;
    }
    let dweller = sub.team == Team::Team1 && sub.outpost && card.team == Team::FriendlyNpc;
    let specific_rule = rule_ids
        .iter()
        .any(|i| !i.eq_ignore_ascii_case("idcard") && !i.eq_ignore_ascii_case("identitycard"));
    if card.team != Team::None && card.team != sub.team && !dweller && specific_rule {
        if pvp {
            return matches!(sub.team, Team::FriendlyNpc | Team::None);
        }
        return false;
    }
    // A card bound to another submarine works only there when restricted.
    card.submarine_specific_id == 0
        || !card.restrict_to_specific_submarine
        || card.submarine_specific_id == sub.specific_id
}
