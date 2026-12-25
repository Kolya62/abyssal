// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Capturing a running round into the save: the current submarine's
//! document regenerated as a lossless edit, and the crew records (skills,
//! experience, health, inventories, last controlled).
//!
//! Rules: `docs/specs/submarine-format.md` §4.9; `docs/specs/save-format.md`
//! §5.9, §6.3, §8.2, §12.7–§12.8; `docs/specs/round-flow.md` §10.

use abyssal_core::collections::{HashMap, HashSet};

use abyssal_content::prefabs::MapPrefabs;
use abyssal_formats::save::archive::SubEntry;
use abyssal_formats::save::session as saved;
use abyssal_formats::save::write::gzip;
use abyssal_sim::legacy;
use abyssal_sim::sim::campaign::{HealthSave, ItemSave};
use abyssal_sim::sim::item_view::ItemPlace;
use abyssal_sim::submarine::{Version, instance_values, parse_version};
use abyssal_sim::{EntityId, EntityKind, IdRemap, Simulation, Submarine};
use abyssal_xml::RawElement;
use abyssal_xml::format::{float_s, parse_float_any};
use abyssal_xml::lossless::{RawDocument, RawNode};

use super::live::Live;
use super::orders::OrderWriter;
use super::origins::OriginMarks;
use crate::round::RoundContent;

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

pub(super) fn team_name(t: abyssal_content::jobs::Team) -> &'static str {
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

/// Writes what talents gave an item (`talents/05-stats-and-effects.md`
/// §5.4); an element that says the same stays as it is.
fn put_item_stats(el: &mut RawElement, it: &ItemSave) {
    let Some(stats) = &it.stats else {
        return;
    };
    let mut new = RawElement::new("itemstats");
    for s in stats.0.iter().filter(|s| s.save) {
        let mut c = RawElement::new("Stat");
        c.set_attr("type", s.stat.name());
        c.set_attr("talent", s.talent.clone());
        c.set_attr("value", float_s(s.value));
        new.push(c);
    }
    let old = el
        .children_mut()
        .iter_mut()
        .find_map(|c| match &mut c.node {
            RawNode::Element(e) if !e.is_hole() && e.is("itemstats") => Some(e),
            _ => None,
        });
    let same = |a: &RawElement, b: &RawElement| {
        let read = |e: &RawElement| -> Vec<Option<String>> {
            let of = |c: &RawElement, k: &str| c.attr(k).map(str::to_ascii_lowercase);
            e.elements()
                .flat_map(|(_, c)| ["type", "talent", "value"].map(|k| of(c, k)))
                .collect()
        };
        read(a) == read(b)
    };
    match old {
        Some(old) if same(old, &new) => {}
        Some(old) => *old = new,
        None => el.push(new),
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
    put_item_stats(el, it);
}

/// A fresh item element (`submarine-format.md` §4.9 step 4).
pub fn fresh_item_element(
    it: &ItemSave,
    written_id: i64,
    rect: [i32; 4],
    ids: &IdMap,
    prefab_tags: &[String],
    is_override: bool,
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
    put_item_stats(&mut el, it);
    if is_override {
        el.set_attr("isoverride", "true");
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
    /// Runtime → written ids, by submarine: each linked submarine that is
    /// loaded has ids of its own.
    pub ids: HashMap<usize, IdMap>,
    /// The written element of every item of the document (runtime id →
    /// element), for items that moved into character inventories.
    pub elements: HashMap<EntityId, RawElement>,
}

impl RegeneratedSub {
    /// The written id of an entity of submarine `sub`.
    pub fn written(&self, sub: usize, id: EntityId) -> Option<i64> {
        self.ids.get(&sub)?.0.get(&id).copied()
    }
}

/// The document of a submarine that is being written: the root of the file,
/// or a `<LinkedSubmarine>` in it.
#[derive(Debug)]
pub struct Doc<'a> {
    /// The document.
    pub root: &'a mut RawElement,
    /// The submarine.
    pub sub: usize,
    /// Its written ids.
    pub ids: &'a IdMap,
    /// File coordinates − the sub-local ones.
    pub offset: [i32; 2],
}

/// Changes a finished document.
pub type Edit<'a> = dyn FnMut(Doc<'_>) + 'a;

/// Visits the document of submarine `sub` and those of the linked
/// submarines that are loaded with it.
pub fn visit_docs(
    root: &mut RawElement,
    subs: &[Submarine],
    sub: usize,
    visit: &mut dyn FnMut(&mut RawElement, usize),
) {
    visit(root, sub);
    let loaded: Vec<Option<usize>> = subs.get(sub).map_or_else(Vec::new, |s| {
        let kinds = s.entities.iter().map(|e| &e.kind);
        kinds
            .filter_map(|k| match k {
                EntityKind::LinkedSub(p) => Some(p.child),
                _ => None,
            })
            .collect()
    });
    let linked = root
        .children_mut()
        .iter_mut()
        .filter_map(|c| match &mut c.node {
            RawNode::Element(e) if !e.is_hole() && e.is("LinkedSubmarine") => Some(e),
            _ => None,
        });
    for (el, child) in linked.zip(loaded) {
        if let Some(child) = child {
            visit_docs(el, subs, child, visit);
        }
    }
}

/// The remap the loader used for a document; `same`: it was not loaded, its
/// ids are those of the round.
fn remap_of(root: &RawElement, sub: &Submarine, same: bool) -> Result<IdRemap, String> {
    if same {
        return Ok(IdRemap::same());
    }
    let ids = root.elements().map(|(_, e)| element_file_id(e));
    IdRemap::new(ids, sub.id_offset).map_err(|e| e.to_string())
}

/// What the writer knows about the whole file.
struct Regeneration<'a> {
    subs: &'a [Submarine],
    items: &'a ItemIndex,
    prefabs: Option<&'a MapPrefabs>,
    prefab_tags: &'a dyn Fn(&str) -> Vec<String>,
    /// Source elements of the items that are in none of the documents they
    /// were loaded from any more.
    sources: HashMap<EntityId, RawElement>,
    ids: HashMap<usize, IdMap>,
    elements: HashMap<EntityId, RawElement>,
    /// The submarine whose document was not loaded.
    fresh: Option<usize>,
}

impl Regeneration<'_> {
    /// The item that was loaded with this id. One made later can have the id
    /// of one that is gone.
    fn loaded(&self, id: EntityId) -> Option<&ItemSave> {
        self.items.get(id).filter(|i| !i.made_later)
    }

    fn is_in(&self, id: EntityId, sub: usize) -> bool {
        self.items.holder(id).is_none() && self.items.root_sub(id) == Some(sub)
    }

    /// One document (§4.9 steps 1–5).
    fn document(
        &mut self,
        root: &mut RawElement,
        sub: usize,
        edit: &mut Edit<'_>,
    ) -> Result<(), String> {
        let Some(record) = self.subs.get(sub) else {
            return Ok(());
        };
        let remap = remap_of(root, record, self.fresh == Some(sub))?;
        let file_ids = root.elements().filter_map(|(_, e)| element_file_id(e));
        let max_file = file_ids.max().unwrap_or(0).max(0);
        // Items that are switched off are nowhere in the round.
        let off: HashSet<EntityId> = record
            .entities
            .iter()
            .filter(|e| e.disabled && matches!(e.kind, EntityKind::Item(_)))
            .map(|e| e.id)
            .collect();
        // Sub-local → file offset from any entity with a rect.
        let mut offset: Option<[i32; 2]> = None;
        let mut ids = IdMap::default();
        let mut own_items: HashSet<EntityId> = HashSet::default();
        for (_, el) in root.elements() {
            let Some(f) = element_file_id(el).filter(|f| *f > 0) else {
                continue;
            };
            let r = remap.get(f);
            if r.is_null() {
                continue;
            }
            let there = self.items.get(r).is_some();
            if !el.is("Item") || (off.contains(&r) && !there) {
                ids.0.insert(r, f);
            } else if self.loaded(r).is_some() {
                ids.0.insert(r, f);
                own_items.insert(r);
            }
            if offset.is_none()
                && let (Some(fr), Some(ent)) = (parse_rect(el), record.entity(r))
            {
                offset = Some([fr[0] - ent.rect.x, fr[1] - ent.rect.y]);
            }
        }
        let offset = offset.unwrap_or([0, 0]);
        let mut next = max_file;
        let mut new_items: Vec<EntityId> = self
            .items
            .iter()
            .filter(|it| !own_items.contains(&it.id) && self.is_in(it.id, sub))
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
        let mut drop_indices = Vec::new();
        let children: Vec<usize> = root.elements().map(|(i, _)| i).collect();
        for i in children {
            let Some(RawNode::Element(el)) = root.children_mut().get_mut(i).map(|c| &mut c.node)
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
            match self.loaded(r) {
                Some(it) => {
                    let rect = (it.body.is_some() && matches!(it.place, ItemPlace::Free))
                        .then(|| file_rect(it));
                    update_item_element(el, it, &ids, rect, &(self.prefab_tags)(&it.identifier));
                    if !self.is_in(r, sub) {
                        self.elements.entry(r).or_insert_with(|| el.clone());
                        drop_indices.push(i);
                    }
                }
                None if off.contains(&r) && self.items.get(r).is_none() => {}
                None => drop_indices.push(i),
            }
        }
        for i in drop_indices.into_iter().rev() {
            root.take_element(i);
        }
        root.drop_holes();
        for id in &new_items {
            let Some(it) = self.items.get(*id) else {
                continue;
            };
            let tags = (self.prefab_tags)(&it.identifier);
            let written = ids.written(*id);
            let rect = file_rect(it);
            let el = match self.sources.get(id) {
                Some(src) => {
                    let mut el = carried_element(src, written);
                    update_item_element(&mut el, it, &ids, Some(rect), &tags);
                    el
                }
                None => {
                    let prefab = self
                        .prefabs
                        .and_then(|p| p.items.get(p.item(&it.identifier)?));
                    let is_override = prefab.is_some_and(|p| p.from_override);
                    fresh_item_element(it, written, rect, &ids, &tags, is_override)
                }
            };
            root.push(el);
        }
        // `save-format.md` §12.6: gameversion = max(target, loaded).
        let target = crate::campaign::TARGET_VERSION;
        let loaded = root.attr("gameversion").unwrap_or("0.0.0.0").to_owned();
        if version_less(&loaded, target) {
            root.set_attr("gameversion", target);
        }
        edit(Doc {
            root,
            sub,
            ids: &ids,
            offset,
        });
        // With what the edit wrote: a moved item is made from it again.
        let runtime: HashMap<i64, EntityId> = ids.0.iter().map(|(r, w)| (*w, *r)).collect();
        for (_, el) in root.elements().filter(|(_, e)| e.is("Item")) {
            if let Some(id) = element_file_id(el).and_then(|f| runtime.get(&f)) {
                self.elements.insert(*id, el.clone());
            }
        }
        self.ids.insert(sub, ids);
        Ok(())
    }
}

/// Values an older version saved that this one overrules: the version of
/// the document is raised, so nobody else would correct them.
fn bring_up_to_date(root: &mut RawElement, prefabs: &MapPrefabs) {
    let version = root.attr("gameversion").and_then(parse_version);
    let version = version.unwrap_or_default();
    for child in root.children_mut() {
        let RawNode::Element(el) = &mut child.node else {
            continue;
        };
        if el.is_hole() {
            continue;
        }
        update_old(el, prefabs, version);
    }
}

/// The same for one item or structure of a document of that version.
pub fn update_old(el: &mut RawElement, prefabs: &MapPrefabs, version: Version) {
    if el.is("Item") {
        update_old_item(el, prefabs, version);
    } else if el.is("Structure") {
        let prefab = prefabs.structure(el.attr("identifier").unwrap_or("").trim());
        let Some(p) = prefab.and_then(|i| prefabs.structures.get(i)) else {
            return;
        };
        for c in legacy::structure_changes(&el.to_element(), p, version) {
            put_change(el, c);
        }
    }
}

/// Values of a saved item that a later game version than that of its
/// document overrules.
pub fn update_old_item(el: &mut RawElement, prefabs: &MapPrefabs, age: impl Into<legacy::Age>) {
    let prefab = prefabs.item(el.attr("identifier").unwrap_or("").trim());
    let Some(p) = prefab.and_then(|i| prefabs.items.get(i)) else {
        return;
    };
    for c in legacy::item_changes(&el.to_element(), p, age) {
        put_change(el, c);
    }
    adopt(el, p.from_override);
}

/// Whether the prefab of an item comes from an `<Override>` decides whether
/// the values saved with it count (`submarine-format.md` §3.3 step 9). The
/// round went by those of the prefab when that has changed: the others go.
fn adopt(el: &mut RawElement, is_override: bool) {
    let was = el.attr("isoverride");
    let was = was.is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
    if was == is_override {
        return;
    }
    if is_override {
        el.set_attr("isoverride", "true");
    } else {
        el.remove_attr("isoverride");
    }
    el.remove_attr("scale");
    for child in el.children_mut() {
        let RawNode::Element(c) = &mut child.node else {
            continue;
        };
        let other = ["upgrade", "itemstats", "previousswapstate", "inventory"];
        if c.is_hole() || other.iter().any(|n| c.is(n)) {
            continue;
        }
        let keep = instance_values(c.name());
        c.retain_attrs(|a| keep.iter().any(|k| a.name.eq_ignore_ascii_case(k)));
    }
}

fn put_change(el: &mut RawElement, change: legacy::Change) {
    let at = match change.child {
        None => {
            el.set_attr(&change.name, change.value);
            return;
        }
        Some(k) => el.elements().nth(k).map(|(i, _)| i),
    };
    let child = at.and_then(|i| el.children_mut().get_mut(i));
    if let Some(RawNode::Element(e)) = child.map(|c| &mut c.node) {
        e.set_attr(&change.name, change.value);
    }
}

/// The element of an item that comes from another submarine or out of an
/// inventory, with the id it gets here. What named entities of the other
/// place goes.
fn carried_element(source: &RawElement, written: i64) -> RawElement {
    let mut el = source.clone();
    el.retain_attrs(|a| {
        !["i", "linked"]
            .iter()
            .any(|n| a.name.eq_ignore_ascii_case(n))
    });
    let inner: Vec<usize> = el
        .elements()
        .filter(|(_, c)| c.is("inventory"))
        .map(|(i, _)| i)
        .collect();
    for i in inner.into_iter().rev() {
        el.take_element(i);
    }
    el.drop_holes();
    el.set_attr("ID", written.to_string());
    el
}

/// Regenerates the document of the current submarine and of the linked ones
/// loaded with it (`submarine-format.md` §4.9). `subs` are the loaded
/// records, `main` is the submarine of the entry; `sources` are the elements
/// of items that came out of inventories; `prefab_tags` gives a prefab's
/// tags; `edit` changes each finished document. Without `prefabs` old values
/// are not brought up to date.
#[allow(clippy::too_many_arguments)]
pub fn regenerate_sub(
    entry: &SubEntry,
    subs: &[Submarine],
    main: usize,
    items: &ItemIndex,
    sources: &HashMap<EntityId, RawElement>,
    prefabs: Option<&MapPrefabs>,
    prefab_tags: &dyn Fn(&str) -> Vec<String>,
    edit: &mut Edit<'_>,
) -> Result<RegeneratedSub, String> {
    let xml = abyssal_formats::save::inflate(&entry.data).map_err(|e| e.to_string())?;
    let mut doc = RawDocument::parse_bytes(&xml).map_err(|e| e.to_string())?;
    let round = Written {
        subs,
        items,
        sources,
        prefabs,
        prefab_tags,
    };
    let (ids, elements) = regenerate_root(&mut doc.root, main, false, &round, edit)?;
    Ok(RegeneratedSub {
        entry: SubEntry {
            name: entry.name.clone(),
            entry_name: entry.entry_name.clone(),
            data: gzip(&doc.to_bytes()),
        },
        ids,
        elements,
    })
}

/// What a document is regenerated from ([`regenerate_sub`]).
pub struct Written<'a> {
    /// The loaded records.
    pub subs: &'a [Submarine],
    /// The items.
    pub items: &'a ItemIndex,
    /// Elements of items that came out of inventories.
    pub sources: &'a HashMap<EntityId, RawElement>,
    /// Brings old values up to date.
    pub prefabs: Option<&'a MapPrefabs>,
    /// A prefab's tags.
    pub prefab_tags: &'a dyn Fn(&str) -> Vec<String>,
}

/// The ids each submarine is written with, and the elements of its items.
pub type Ids = (HashMap<usize, IdMap>, HashMap<EntityId, RawElement>);

/// [`regenerate_sub`] for an element. `fresh`: it was made for this and has
/// the ids of the round.
pub fn regenerate_root(
    root: &mut RawElement,
    main: usize,
    fresh: bool,
    round: &Written<'_>,
    edit: &mut Edit<'_>,
) -> Result<Ids, String> {
    let (subs, items) = (round.subs, round.items);
    let fresh = fresh.then_some(main);
    // Items that changed the submarine take their element along.
    let mut sources = round.sources.clone();
    let mut problem = None;
    visit_docs(root, subs, main, &mut |root, sub| {
        let Some(record) = subs.get(sub) else { return };
        let remap = match remap_of(root, record, fresh == Some(sub)) {
            Ok(r) => r,
            Err(e) => {
                problem = Some(e);
                return;
            }
        };
        if let Some(p) = round.prefabs {
            bring_up_to_date(root, p);
        }
        for (_, el) in root.elements().filter(|(_, e)| e.is("Item")) {
            let id = element_file_id(el).filter(|f| *f > 0).map(|f| remap.get(f));
            let Some(id) = id.filter(|i| !i.is_null()) else {
                continue;
            };
            let moved = items.get(id).is_some_and(|i| {
                !i.made_later
                    && items.holder(id).is_none()
                    && items.root_sub(id).is_some_and(|s| s != sub)
            });
            if moved {
                sources.insert(id, el.clone());
            }
        }
    });
    if let Some(e) = problem {
        return Err(e);
    }
    let mut work = Regeneration {
        subs,
        items,
        prefabs: round.prefabs,
        prefab_tags: round.prefab_tags,
        sources,
        ids: HashMap::default(),
        elements: HashMap::default(),
        fresh,
    };
    let mut problem = None;
    visit_docs(root, subs, main, &mut |root, sub| {
        if let Err(e) = work.document(root, sub, edit) {
            problem.get_or_insert(e);
        }
    });
    match problem {
        Some(e) => Err(e),
        None => Ok((work.ids, work.elements)),
    }
}

fn version_less(a: &str, b: &str) -> bool {
    let p = |v: &str| -> Vec<u32> {
        v.split('.')
            .map(|x| x.trim().parse().unwrap_or(0))
            .collect()
    };
    p(a) < p(b)
}

/// What the records of characters are written from.
pub struct Records<'a> {
    /// The items.
    pub items: &'a ItemIndex,
    /// The source elements of items.
    pub sources: &'a HashMap<EntityId, RawElement>,
    /// The state of their components.
    pub live: &'a Live<'a>,
    /// Where items that must not be taken come from.
    pub origins: &'a OriginMarks,
}

/// The `inventory` record of a character (`save-format.md` §5.9.4): every
/// distinct item in slot order with its slots and nested containers.
pub fn inventory_record(
    sim: &Simulation,
    character: EntityId,
    records: &Records<'_>,
) -> Option<saved::Inventory> {
    let store = sim.inventories()?;
    let inv = store.get(store.character_inventory(character)?)?;
    Some(slots_record(&inv.slots, records, 0))
}

/// The items of an inventory, in the order of their first slot.
fn slots_record(slots: &[Vec<EntityId>], records: &Records<'_>, depth: usize) -> saved::Inventory {
    let mut order: Vec<EntityId> = Vec::new();
    let mut at: HashMap<EntityId, Vec<i32>> = HashMap::default();
    for (i, stack) in slots.iter().enumerate() {
        for &id in stack {
            if !order.contains(&id) {
                order.push(id);
            }
            at.entry(id).or_default().push(i as i32);
        }
    }
    let items = order.into_iter().filter_map(|id| {
        let slots = at.remove(&id).unwrap_or_default();
        item_record(id, slots, records, depth)
    });
    saved::Inventory::new(items.collect())
}

fn item_record(
    id: EntityId,
    slots: Vec<i32>,
    records: &Records<'_>,
    depth: usize,
) -> Option<saved::InventoryItem> {
    if depth > 16 {
        return None;
    }
    let it = records.items.get(id)?;
    let ids = IdMap::default();
    let tags = records.live.prefab_tags(&it.identifier);
    let written = i64::from(id.0);
    let mut el = match records.sources.get(&id) {
        // Nested inventories and `i` are written by the record.
        Some(src) => {
            let mut e = carried_element(src, written);
            update_item_element(&mut e, it, &ids, None, &tags);
            e
        }
        None => {
            let is_override = records.live.is_override(&it.identifier);
            let rect = [0, 0, it.rect.w, it.rect.h];
            fresh_item_element(it, written, rect, &ids, &tags, is_override)
        }
    };
    records.live.item(&mut el, id);
    records.origins.put(&mut el, id);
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
        .map(|c| slots_record(c, records, depth + 1))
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

/// The names of the jobs as records have them.
pub(crate) fn job_name(content: &RoundContent) -> impl Fn(&str) -> String + '_ {
    move |id: &str| {
        content
            .texts
            .current
            .get_pinned(&format!("JobName.{id}"))
            .map_or_else(|| id.to_owned(), str::to_owned)
    }
}

/// Updates what a record says of the person: `info`, health and inventory.
pub fn update_person(
    rec: &mut saved::CharacterInfo,
    sim: &Simulation,
    character: EntityId,
    info: Option<&abyssal_content::jobs::CharacterInfo>,
    records: &Records<'_>,
    job_name: &dyn Fn(&str) -> String,
) {
    if let Some(info) = info {
        rec.name = info.name.clone();
        rec.experience_points = info.experience;
        rec.additional_talent_points = info.additional_talent_points;
        rec.start_items_given = info.start_items_given;
        crate::round::crew::talents_to_record(info, rec);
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
    if let Some(h) = sim.health_save(character) {
        let fresh = health_record(&h);
        match &mut rec.health {
            Some(old) => old.replace_keeping_unresolved(fresh),
            None => rec.health = Some(fresh),
        }
    }
    if let Some(inv) = inventory_record(sim, character, records) {
        match &mut rec.inventory {
            Some(old) => {
                for issue in old.replace_keeping_unresolved(inv.items) {
                    tracing::warn!("save: {}: {issue:?}", rec.name);
                }
            }
            None => rec.inventory = Some(inv),
        }
    }
}

/// Updates a crew record from its live character (`save-format.md` §5.9):
/// what the info says, health, inventory, orders, whether it was the last
/// one controlled.
pub fn update_crew_record(
    rec: &mut saved::CharacterInfo,
    sim: &Simulation,
    character: EntityId,
    last_controlled: bool,
    records: &Records<'_>,
    orders: &OrderWriter<'_>,
    job_name: &dyn Fn(&str) -> String,
) {
    let info = sim.character_info(character).cloned();
    update_person(rec, sim, character, info.as_ref(), records, job_name);
    rec.last_controlled = last_controlled;
    rec.hull = orders.hull(character);
    if let Some(m) = sim.member_state(character) {
        rec.crew_list_index = m.list_index;
    }
    // Orders nobody could be given yet stay as they are: the ids in the
    // documents do not change.
    if !sim.orders_waiting(character) {
        rec.orders = Some(orders.orders(character));
    }
}
