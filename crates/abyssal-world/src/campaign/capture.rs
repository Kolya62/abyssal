// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Capturing a running round into the save: the current submarine's
//! document regenerated as a lossless edit, and the crew records (skills,
//! experience, health, inventories, last controlled).
//!
//! Rules: `docs/specs/submarine-format.md` §4.9; `docs/specs/save-format.md`
//! §5.9, §6.3, §8.2, §12.7–§12.8; `docs/specs/round-flow.md` §10.

use std::collections::{HashMap, HashSet};

use abyssal_formats::save::archive::SubEntry;
use abyssal_formats::save::session as saved;
use abyssal_formats::save::write::gzip;
use abyssal_sim::sim::campaign::{HealthSave, ItemSave};
use abyssal_sim::sim::item_view::ItemPlace;
use abyssal_sim::{EntityId, IdRemap, Simulation, Submarine};
use abyssal_xml::RawElement;
use abyssal_xml::format::{float_s, parse_float_any};
use abyssal_xml::lossless::{RawDocument, RawNode};

/// The live items by id, with root lookups.
pub struct ItemIndex {
    items: HashMap<EntityId, ItemSave>,
    order: Vec<EntityId>,
}

impl ItemIndex {
    /// Indexes the simulation's items.
    pub fn new(saves: Vec<ItemSave>) -> Self {
        let order = saves.iter().map(|s| s.id).collect();
        Self {
            items: saves.into_iter().map(|s| (s.id, s)).collect(),
            order,
        }
    }

    /// An item.
    pub fn get(&self, id: EntityId) -> Option<&ItemSave> {
        self.items.get(&id)
    }

    /// Items in item list order.
    pub fn iter(&self) -> impl Iterator<Item = &ItemSave> {
        self.order.iter().filter_map(|id| self.items.get(id))
    }

    /// The character whose inventory holds the item (directly or through
    /// containers).
    pub fn holder(&self, id: EntityId) -> Option<EntityId> {
        let mut cur = id;
        for _ in 0..64 {
            match self.items.get(&cur)?.place {
                ItemPlace::Free => return None,
                ItemPlace::Character { character, .. } => return Some(character),
                ItemPlace::Container { container, .. } => cur = container,
            }
        }
        None
    }

    /// The submarine of the item's root container (the item itself when
    /// free).
    pub fn root_sub(&self, id: EntityId) -> Option<usize> {
        let mut cur = id;
        for _ in 0..64 {
            let it = self.items.get(&cur)?;
            match it.place {
                ItemPlace::Free => return Some(it.sub),
                ItemPlace::Character { .. } => return None,
                ItemPlace::Container { container, .. } => cur = container,
            }
        }
        None
    }
}

/// Runtime id → the id written in this save (`submarine-format.md` §4.9
/// step 1).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IdMap(pub HashMap<EntityId, i64>);

impl IdMap {
    /// The written id (the runtime id when the item is not in the
    /// submarine file).
    pub fn written(&self, id: EntityId) -> i64 {
        self.0.get(&id).copied().unwrap_or(i64::from(id.0))
    }
}

fn element_file_id(el: &RawElement) -> Option<i64> {
    el.attr("ID")
        .and_then(|v| v.trim().parse::<i32>().ok())
        .map(i64::from)
}

fn parse_rect(el: &RawElement) -> Option<[i32; 4]> {
    let v: Vec<i32> = el
        .attr("rect")?
        .split(',')
        .map(|p| p.trim().parse::<f32>().map(|f| f as i32))
        .collect::<Result<_, _>>()
        .ok()?;
    (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])
}

fn same_tags(a: &[String], b: &[String]) -> bool {
    a.len() == b.len()
        && a.iter()
            .all(|t| b.iter().any(|u| u.eq_ignore_ascii_case(t)))
}

fn split_tags(v: &str) -> Vec<String> {
    v.split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The `contained` text of one container (slots `,`, stacks `;`).
fn contained_text(slots: &[Vec<EntityId>], ids: &IdMap) -> String {
    slots
        .iter()
        .map(|stack| {
            stack
                .iter()
                .map(|i| ids.written(*i).to_string())
                .collect::<Vec<_>>()
                .join(";")
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn team_name(t: abyssal_content::jobs::Team) -> &'static str {
    use abyssal_content::jobs::Team;
    match t {
        Team::None => "None",
        Team::Team1 => "Team1",
        Team::Team2 => "Team2",
        Team::FriendlyNpc => "FriendlyNPC",
    }
}

fn color_text(c: [u8; 4]) -> String {
    format!("{},{},{},{}", c[0], c[1], c[2], c[3])
}

/// Writes the ID card properties (`character-info.md` §9.1) into an
/// `IdCard` element, changing only values that differ.
fn put_id_card(el: &mut RawElement, card: &abyssal_sim::sim::info::idcard::IdCard) {
    let mut set = |name: &str, value: String| {
        if el.attr(name) != Some(value.as_str()) {
            el.set_attr(name, value);
        }
    };
    set("TeamID", team_name(card.team).to_owned());
    set(
        "SubmarineSpecificID",
        card.submarine_specific_id.to_string(),
    );
    set(
        "RestrictToSpecificSubmarine",
        abyssal_xml::format::bool_s(card.restrict_to_specific_submarine).to_owned(),
    );
    set("OwnerTags", card.owner_tags.join(","));
    set("Description", card.description.clone());
    set("OwnerName", card.owner_name.clone());
    set("OwnerJobId", card.owner_job_id.clone());
    let names = [
        "OwnerHairIndex",
        "OwnerBeardIndex",
        "OwnerMoustacheIndex",
        "OwnerFaceAttachmentIndex",
    ];
    for (n, v) in names.iter().zip(card.owner_indices) {
        set(n, v.to_string());
    }
    let names = ["OwnerHairColor", "OwnerFacialHairColor", "OwnerSkinColor"];
    for (n, v) in names.iter().zip(card.owner_colors) {
        set(n, color_text(v));
    }
    set(
        "OwnerSheetIndex",
        format!(
            "{},{}",
            float_s(card.owner_sheet_index[0]),
            float_s(card.owner_sheet_index[1])
        ),
    );
}

/// The condition percentage of an item.
fn condition_percentage(it: &ItemSave) -> f32 {
    if it.condition.1 > 0.0 {
        it.condition.0 / it.condition.1 * 100.0
    } else {
        0.0
    }
}

/// Updates an item element from live state (`submarine-format.md` §4.9
/// step 3); `rect` is the new file rect when the item moved.
fn update_item_element(
    el: &mut RawElement,
    it: &ItemSave,
    ids: &IdMap,
    rect: Option<[i32; 4]>,
    prefab_tags: &[String],
) {
    let pct = condition_percentage(it);
    let old = el.attr("conditionpercentage").and_then(parse_float_any);
    if old.is_none_or(|o| (o - pct).abs() > 1e-4) {
        el.set_attr("conditionpercentage", float_s(pct));
    }
    el.remove_attr("condition");
    if let Some(r) = rect
        && parse_rect(el).is_none_or(|o| o[0] != r[0] || o[1] != r[1])
    {
        let (w, h) = parse_rect(el).map_or((r[2], r[3]), |o| (o[2], o[3]));
        el.set_attr("rect", format!("{},{},{},{}", r[0], r[1], w, h));
    }
    let source_tags = el.attr("tags").map(split_tags);
    let reference = source_tags.as_deref().unwrap_or(prefab_tags);
    if !same_tags(&it.tags, reference) {
        el.set_attr("tags", it.tags.join(","));
    }
    // Containers, in component order.
    let mut k = 0;
    for child in el.children_mut().iter_mut() {
        let RawNode::Element(c) = &mut child.node else {
            continue;
        };
        if c.is_hole() {
            continue;
        }
        if c.is("ItemContainer") {
            if let Some(slots) = it.containers.get(k) {
                let text = contained_text(slots, ids);
                if c.attr("contained").unwrap_or("") != text {
                    c.set_attr("contained", text);
                }
            }
            k += 1;
        } else if c.is("IdCard")
            && let Some(card) = &it.id_card
        {
            put_id_card(c, card);
        }
    }
    for slots in it.containers.iter().skip(k) {
        let mut c = RawElement::new("ItemContainer");
        c.set_attr("contained", contained_text(slots, ids));
        el.push(c);
    }
    if let Some(card) = &it.id_card
        && el.child("IdCard").is_none()
    {
        let mut c = RawElement::new("IdCard");
        put_id_card(&mut c, card);
        el.push(c);
    }
}

/// A fresh item element (`submarine-format.md` §4.9 step 4).
pub fn fresh_item_element(
    it: &ItemSave,
    written_id: i64,
    rect: [i32; 4],
    ids: &IdMap,
    prefab_tags: &[String],
) -> RawElement {
    let mut el = RawElement::new("Item");
    el.set_attr("name", "");
    el.set_attr("identifier", it.identifier.clone());
    el.set_attr("ID", written_id.to_string());
    el.set_attr("markedfordeconstruction", "False");
    el.set_attr(
        "rect",
        format!("{},{},{},{}", rect[0], rect[1], rect[2], rect[3]),
    );
    if !same_tags(&it.tags, prefab_tags) {
        el.set_attr("tags", it.tags.join(","));
    }
    for slots in &it.containers {
        let mut c = RawElement::new("ItemContainer");
        c.set_attr("contained", contained_text(slots, ids));
        el.push(c);
    }
    if let Some(card) = &it.id_card {
        let mut c = RawElement::new("IdCard");
        put_id_card(&mut c, card);
        el.push(c);
    }
    el.set_attr("conditionpercentage", float_s(condition_percentage(it)));
    el
}

/// The live rect of an item in sub-local coordinates (top-left, y-up): the
/// body centre when it has an enabled body.
fn live_local_rect(it: &ItemSave) -> [f32; 4] {
    let w = it.rect.w as f32;
    let h = it.rect.h as f32;
    match it.body {
        Some(c) => [c[0] - w / 2.0, c[1] + h / 2.0, w, h],
        None => [it.rect.x as f32, it.rect.y as f32, w, h],
    }
}

/// Result of a submarine regeneration.
#[derive(Debug, Clone)]
pub struct RegeneratedSub {
    /// The new entry.
    pub entry: SubEntry,
    /// Runtime → written ids.
    pub ids: IdMap,
    /// The written element of every item of the document (runtime id →
    /// element), for items that moved into character inventories.
    pub elements: HashMap<EntityId, RawElement>,
}

/// Regenerates the current submarine's document (`submarine-format.md`
/// §4.9). `sub` is the loaded record of the main submarine with index
/// `main`; `prefab_tags` gives a prefab's tags.
pub fn regenerate_sub(
    entry: &SubEntry,
    sub: &Submarine,
    main: usize,
    items: &ItemIndex,
    prefab_tags: &dyn Fn(&str) -> Vec<String>,
) -> Result<RegeneratedSub, String> {
    let xml = abyssal_formats::save::inflate(&entry.data).map_err(|e| e.to_string())?;
    let mut doc = RawDocument::parse_bytes(&xml).map_err(|e| e.to_string())?;
    let file_ids: Vec<Option<i64>> = doc
        .root
        .elements()
        .map(|(_, e)| element_file_id(e))
        .collect();
    let remap = IdRemap::new(file_ids.iter().copied(), sub.id_offset).map_err(|e| e.to_string())?;
    let max_file = file_ids.iter().flatten().copied().max().unwrap_or(0);
    // Sub-local → file offset from any entity with a rect.
    let mut offset: Option<[i32; 2]> = None;
    let mut ids = IdMap::default();
    let mut source_items: HashSet<EntityId> = HashSet::new();
    for (_, el) in doc.root.elements() {
        let Some(f) = element_file_id(el).filter(|f| *f > 0) else {
            continue;
        };
        let r = remap.get(f);
        if r.is_null() {
            continue;
        }
        ids.0.insert(r, f);
        if el.is("Item") {
            source_items.insert(r);
        }
        if offset.is_none()
            && let (Some(fr), Some(ent)) = (parse_rect(el), sub.entity(r))
        {
            offset = Some([fr[0] - ent.rect.x, fr[1] - ent.rect.y]);
        }
    }
    let offset = offset.unwrap_or([0, 0]);
    let in_main = |id: EntityId| items.holder(id).is_none() && items.root_sub(id) == Some(main);
    let mut next = max_file;
    let mut new_items: Vec<EntityId> = items
        .iter()
        .filter(|it| !source_items.contains(&it.id) && in_main(it.id))
        .map(|it| it.id)
        .collect();
    new_items.sort_by_key(|i| i.0);
    for id in &new_items {
        next += 1;
        ids.0.insert(*id, next);
    }
    let file_rect = |it: &ItemSave| {
        let l = live_local_rect(it);
        [
            l[0] as i32 + offset[0],
            l[1] as i32 + offset[1],
            l[2] as i32,
            l[3] as i32,
        ]
    };
    // Pass over the document: keep, update or drop.
    let mut elements = HashMap::new();
    let mut drop_indices = Vec::new();
    let children: Vec<usize> = doc.root.elements().map(|(i, _)| i).collect();
    for i in children {
        let Some(RawNode::Element(el)) = doc.root.children_mut().get_mut(i).map(|c| &mut c.node)
        else {
            continue;
        };
        if !el.is("Item") {
            continue;
        }
        let Some(f) = element_file_id(el).filter(|f| *f > 0) else {
            continue;
        };
        let r = remap.get(f);
        match items.get(r) {
            Some(it) => {
                let rect = (it.body.is_some() && matches!(it.place, ItemPlace::Free))
                    .then(|| file_rect(it));
                update_item_element(el, it, &ids, rect, &prefab_tags(&it.identifier));
                elements.insert(r, el.clone());
                if !in_main(r) {
                    drop_indices.push(i);
                }
            }
            None => drop_indices.push(i),
        }
    }
    for i in drop_indices.into_iter().rev() {
        doc.root.take_element(i);
    }
    doc.root.drop_holes();
    for id in &new_items {
        let Some(it) = items.get(*id) else { continue };
        let el = fresh_item_element(
            it,
            ids.written(*id),
            file_rect(it),
            &ids,
            &prefab_tags(&it.identifier),
        );
        doc.root.push(el);
    }
    // §12.6: gameversion = max(target, loaded).
    let target = crate::campaign::TARGET_VERSION;
    let loaded = doc.root.attr("gameversion").unwrap_or("0.0.0.0").to_owned();
    if version_less(&loaded, target) {
        doc.root.set_attr("gameversion", target);
    }
    let bytes = doc.to_bytes();
    Ok(RegeneratedSub {
        entry: SubEntry {
            name: entry.name.clone(),
            entry_name: entry.entry_name.clone(),
            data: gzip(&bytes),
        },
        ids,
        elements,
    })
}

fn version_less(a: &str, b: &str) -> bool {
    let p = |v: &str| -> Vec<u32> {
        v.split('.')
            .map(|x| x.trim().parse().unwrap_or(0))
            .collect()
    };
    p(a) < p(b)
}

/// The `inventory` record of a character (`save-format.md` §5.9.4): every
/// distinct item in slot order with its slots and nested containers.
pub fn inventory_record(
    sim: &Simulation,
    character: EntityId,
    items: &ItemIndex,
    sources: &HashMap<EntityId, RawElement>,
    prefab_tags: &dyn Fn(&str) -> Vec<String>,
) -> Option<saved::Inventory> {
    let store = sim.inventories()?;
    let inv = store.get(store.character_inventory(character)?)?;
    let mut order: Vec<EntityId> = Vec::new();
    let mut slots: HashMap<EntityId, Vec<i32>> = HashMap::new();
    for (i, stack) in inv.slots.iter().enumerate() {
        for &id in stack {
            if !order.contains(&id) {
                order.push(id);
            }
            slots.entry(id).or_default().push(i as i32);
        }
    }
    let out = order
        .into_iter()
        .filter_map(|id| {
            item_record(
                id,
                slots.remove(&id).unwrap_or_default(),
                items,
                sources,
                prefab_tags,
                0,
            )
        })
        .collect();
    Some(saved::Inventory::new(out))
}

fn item_record(
    id: EntityId,
    slots: Vec<i32>,
    items: &ItemIndex,
    sources: &HashMap<EntityId, RawElement>,
    prefab_tags: &dyn Fn(&str) -> Vec<String>,
    depth: usize,
) -> Option<saved::InventoryItem> {
    if depth > 16 {
        return None;
    }
    let it = items.get(id)?;
    let ids = IdMap::default();
    let tags = prefab_tags(&it.identifier);
    let mut el = match sources.get(&id) {
        Some(src) => {
            let mut e = src.clone();
            // Nested inventories and `i` are written by the record.
            e.retain_attrs(|a| !a.name.eq_ignore_ascii_case("i"));
            let keep: Vec<usize> = e
                .elements()
                .filter(|(_, c)| c.is("inventory"))
                .map(|(i, _)| i)
                .collect();
            for i in keep.into_iter().rev() {
                e.take_element(i);
            }
            e.drop_holes();
            e.set_attr("ID", id.0.to_string());
            update_item_element(&mut e, it, &ids, None, &tags);
            e
        }
        None => fresh_item_element(
            it,
            i64::from(id.0),
            [0, 0, it.rect.w, it.rect.h],
            &ids,
            &tags,
        ),
    };
    // Item containers inside an inventory carry their contents as nested
    // inventories, not as `contained` ids.
    for child in el.children_mut().iter_mut() {
        if let RawNode::Element(c) = &mut child.node
            && c.is("ItemContainer")
        {
            c.set_attr("contained", "");
        }
    }
    let inventories = it
        .containers
        .iter()
        .map(|cslots| {
            let mut order: Vec<EntityId> = Vec::new();
            let mut at: HashMap<EntityId, Vec<i32>> = HashMap::new();
            for (i, stack) in cslots.iter().enumerate() {
                for &c in stack {
                    if !order.contains(&c) {
                        order.push(c);
                    }
                    at.entry(c).or_default().push(i as i32);
                }
            }
            saved::Inventory::new(
                order
                    .into_iter()
                    .filter_map(|c| {
                        item_record(
                            c,
                            at.remove(&c).unwrap_or_default(),
                            items,
                            sources,
                            prefab_tags,
                            depth + 1,
                        )
                    })
                    .collect(),
            )
        })
        .collect();
    Some(saved::InventoryItem::new(el, slots, inventories))
}

/// The `health` record of a character (`save-format.md` §5.9.5).
pub fn health_record(h: &HealthSave) -> saved::Health {
    saved::Health {
        severed_joints: h
            .severed_joints
            .split(',')
            .filter_map(|v| v.trim().parse().ok())
            .collect(),
        afflictions: h
            .body
            .iter()
            .map(|a| saved::Affliction::new(&a.identifier, a.strength))
            .collect(),
        limbs: h
            .limbs
            .iter()
            .enumerate()
            .map(|(i, l)| {
                saved::LimbHealth::new(
                    i as i32,
                    l.iter()
                        .map(|a| saved::Affliction::new(&a.identifier, a.strength))
                        .collect(),
                )
            })
            .collect(),
        ..saved::Health::default()
    }
}

/// Updates a crew record from its live character (`save-format.md` §5.9):
/// skills, experience, health, inventory, last controlled; orders are not
/// captured (dropped, round-flow §8 step 11d clears them anyway).
#[allow(clippy::too_many_arguments)]
pub fn update_crew_record(
    rec: &mut saved::CharacterInfo,
    sim: &Simulation,
    character: EntityId,
    last_controlled: bool,
    items: &ItemIndex,
    sources: &HashMap<EntityId, RawElement>,
    prefab_tags: &dyn Fn(&str) -> Vec<String>,
    job_name: &dyn Fn(&str) -> String,
) {
    if let Some(info) = sim.character_info(character) {
        rec.name = info.name.clone();
        rec.experience_points = info.experience;
        rec.additional_talent_points = info.additional_talent_points;
        rec.start_items_given = info.start_items_given;
        if let Some(job) = &info.job {
            let j = rec.job.get_or_insert_with(saved::Job::default);
            j.identifier = job.identifier().to_owned();
            j.name = job_name(job.identifier());
            for s in &job.skills {
                match j
                    .skills
                    .iter_mut()
                    .find(|k| k.identifier.eq_ignore_ascii_case(&s.identifier))
                {
                    Some(k) => k.level = s.level,
                    None => j.skills.push(saved::Skill {
                        identifier: s.identifier.clone(),
                        level: s.level,
                        ..saved::Skill::default()
                    }),
                }
            }
        }
    }
    rec.last_controlled = last_controlled;
    rec.hull = None;
    if let Some(h) = sim.health_save(character) {
        let fresh = health_record(&h);
        match &mut rec.health {
            Some(old) => old.replace_keeping_unresolved(fresh),
            None => rec.health = Some(fresh),
        }
    }
    if let Some(inv) = inventory_record(sim, character, items, sources, prefab_tags) {
        match &mut rec.inventory {
            Some(old) => {
                for issue in old.replace_keeping_unresolved(inv.items) {
                    tracing::warn!("save: {}: {issue:?}", rec.name);
                }
            }
            None => rec.inventory = Some(inv),
        }
    }
    rec.orders = None;
}
