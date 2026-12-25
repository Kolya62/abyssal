// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Exchanging items of the submarine for others: what fits where, what it
//! costs, buying it, taking it back. The exchange itself happens when the
//! next journey begins ([`super::document::swap_items`]).
//!
//! Rules: `docs/specs/campaign-ui/03-upgrades-shipyard.md` §1, §4.

use std::collections::BTreeSet;

use abyssal_content::prefabs::ItemPrefab;
use abyssal_content::prefabs::upgrades::UpgradeCategory;
use abyssal_sim::EntityId;
use abyssal_sim::ids::IdRemap;
use abyssal_xml::{RawDocument, RawElement, values};

use super::Refit;
use super::document::{self, Marks};
use crate::round::{RoundContent, RoundView};

/// An item that can be exchanged.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    /// Its id in the submarine's document.
    pub id: i64,
    /// The item in the running round.
    pub entity: EntityId,
    /// Its prefab.
    pub prefab: usize,
    /// Its tags.
    pub tags: Vec<String>,
    /// What waits for it, and what is paid already.
    pub marks: Marks,
    /// Items linked to it, by document id.
    links: BTreeSet<i64>,
    /// The marks differ from the document's.
    changed: bool,
}

/// The tag of an empty mount.
const HARDPOINT: &str = "hardpoint";

/// The item is an empty mount.
pub fn is_hardpoint(p: &ItemPrefab) -> bool {
    p.tags.iter().any(|t| t.eq_ignore_ascii_case(HARDPOINT))
}

fn flag(el: &RawElement, name: &str) -> Option<bool> {
    values::parse_bool(el.attr(name)?).ok()
}

/// Reads the exchangeable items of the current submarine, unless they are
/// known already.
pub fn prepare(view: &mut RoundView<'_>, content: &RoundContent) {
    let main = view.info.main_sub;
    let Some(session) = view.session.as_deref_mut() else {
        return;
    };
    let name = session.archive.session.submarine.clone();
    let Some(record) = view.records.submarines.get(main) else {
        return;
    };
    // Another round may have given the items other ids.
    let known = &session.services.refit;
    if known.sub == name && known.id_offset == record.id_offset {
        return;
    }
    let slots = session
        .current_sub()
        .ok_or_else(|| "no submarine document".to_owned())
        .and_then(|e| abyssal_formats::save::inflate(&e.data).map_err(|e| e.to_string()))
        .and_then(|xml| RawDocument::parse_bytes(&xml).map_err(|e| e.to_string()));
    let doc = match slots {
        Ok(d) => d,
        Err(e) => {
            tracing::error!("reading the submarine \"{name}\" failed: {e}");
            return;
        }
    };
    let file_id = |e: &RawElement| e.attr("ID").and_then(|v| v.trim().parse::<i64>().ok());
    let all = doc.root.elements().map(|(_, e)| file_id(e));
    let Ok(remap) = IdRemap::new(all, record.id_offset) else {
        return;
    };
    let mut refit = Refit {
        sub: name,
        id_offset: record.id_offset,
        ..Refit::default()
    };
    // The links of a pair stand on either of them.
    let mut links: Vec<(i64, i64)> = Vec::new();
    for (_, el) in doc.root.elements().filter(|(_, e)| e.is("Item")) {
        let Some(id) = file_id(el) else {
            continue;
        };
        for other in document::ids(el, "linked") {
            if let Ok(o) = other.parse() {
                links.push((id, o));
                links.push((o, id));
            }
        }
        if let Some(slot) = read_slot(el, id, remap.get(id), record, &content.prefabs) {
            refit.slots.insert(id, slot);
        }
    }
    for (a, b) in links {
        if let Some(s) = refit.slots.get_mut(&a) {
            s.links.insert(b);
        }
    }
    session.services.refit = refit;
}

fn read_slot(
    el: &RawElement,
    id: i64,
    entity: EntityId,
    sub: &abyssal_sim::Submarine,
    prefabs: &abyssal_content::prefabs::MapPrefabs,
) -> Option<Slot> {
    let name = el.attr("identifier").or_else(|| el.attr("name"))?;
    let index = prefabs.item(name)?;
    let p = prefabs.items.get(index)?;
    let player = sub.sub_type.eq_ignore_ascii_case("player");
    // In a player's submarine only turrets may be exchanged by default.
    let allowed = flag(el, "AllowSwapping")
        .unwrap_or_else(|| !player || document::has_tag(el, "turret", prefabs));
    // What feeds turrets has marks too, but is never offered by itself.
    if p.swappable.is_none() || !allowed || flag(el, "hiddeningame") == Some(true) {
        return None;
    }
    Some(Slot {
        id,
        entity,
        prefab: index,
        tags: el
            .attr("tags")
            .map(|t| t.split(',').map(|t| t.trim().to_owned()).collect())
            .unwrap_or_else(|| p.tags.clone()),
        marks: Marks {
            pending: el
                .attr("pendingswap")
                .map(|v| v.trim().to_owned())
                .filter(|v| prefabs.item(v).is_some()),
            available: document::ids(el, "availableswaps"),
            bought: flag(el, "PurchasedNewSwap").unwrap_or(false),
        },
        links: BTreeSet::new(),
        changed: false,
    })
}

/// The marks to write into the document.
pub fn marks(refit: &Refit, sub: &str) -> std::collections::BTreeMap<i64, Marks> {
    refit
        .slots
        .values()
        .filter(|s| refit.sub == sub && (s.changed || s.marks.pending.is_some()))
        .map(|s| (s.id, s.marks.clone()))
        .collect()
}

/// An exchangeable item.
pub fn slot<'a>(view: &'a RoundView<'_>, id: i64) -> Option<&'a Slot> {
    view.session.as_deref()?.services.refit.slots.get(&id)
}

/// The items of a category, in document order.
pub fn slots_of<'a>(view: &'a RoundView<'_>, category: &UpgradeCategory) -> Vec<&'a Slot> {
    view.session
        .as_deref()
        .into_iter()
        .flat_map(|s| s.services.refit.slots.values())
        .filter(|s| {
            category
                .items
                .iter()
                .any(|i| s.tags.iter().any(|t| t.eq_ignore_ascii_case(i)))
        })
        .collect()
}

/// A category has something to exchange here (§1 "Has swappable items").
pub fn has_slots(view: &RoundView<'_>, content: &RoundContent, category: &UpgradeCategory) -> bool {
    let factions = factions(view);
    slots_of(view, category).into_iter().any(|s| {
        let Some(p) = content.prefabs.items.get(s.prefab) else {
            return false;
        };
        p.swappable
            .as_ref()
            .is_some_and(|w| w.sold_at(factions.of()))
            || content.prefabs.items.iter().any(|other| {
                other.swappable.as_ref().is_some_and(|w| {
                    w.replacement_on_uninstall
                        .eq_ignore_ascii_case(&p.identifier)
                })
            })
    })
}

/// The factions of the current location: its own, the second, the first
/// owner.
struct Factions([Option<String>; 3]);

impl Factions {
    fn of(&self) -> [Option<&str>; 3] {
        [0, 1, 2].map(|i| self.0[i].as_deref())
    }
}

fn factions(view: &RoundView<'_>) -> Factions {
    let l = super::super::location(view);
    Factions([
        l.and_then(|l| l.faction.clone()),
        l.and_then(|l| l.secondary_faction.clone()),
        l.and_then(|l| l.original_faction.clone()),
    ])
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// A slot can take an item (§4.3 "Can be swapped to"). `or_empty`: a
/// prefab whose empty mount counts as well.
fn fits(
    own: &ItemPrefab,
    marks: &Marks,
    new: &ItemPrefab,
    or_empty: Option<&str>,
    sub_type: &str,
    factions: &Factions,
) -> bool {
    if same(&own.identifier, &new.identifier) {
        return true;
    }
    let (Some(from), Some(to)) = (&own.swappable, &new.swappable) else {
        return false;
    };
    if to.is_blocked_in(sub_type) {
        return false;
    }
    if marks.available.iter().any(|a| same(a, &new.identifier)) {
        return true;
    }
    if or_empty.is_some_and(|e| same(e, &to.replacement_on_uninstall)) {
        return true;
    }
    same(&to.swap_identifier, &from.swap_identifier) && to.sold_at(factions.of())
}

fn main_type(view: &RoundView<'_>) -> String {
    super::main_sub(view).map_or_else(|| "Player".to_owned(), |s| s.sub_type.clone())
}

/// The items exchanged together with a slot, itself included: those that
/// share a linked item that goes along (§1 "Linked swap group"). In
/// document order: the first one leads.
pub fn group(view: &RoundView<'_>, content: &RoundContent, id: i64) -> Vec<i64> {
    let mut out = BTreeSet::from([id]);
    let Some(refit) = view.session.as_deref().map(|s| &s.services.refit) else {
        return vec![id];
    };
    let item = |i: usize| content.prefabs.items.get(i);
    let own = refit
        .slots
        .get(&id)
        .and_then(|s| Some((s, item(s.prefab)?)));
    let Some((slot, own)) = own else {
        return vec![id];
    };
    let Some(swap) = &own.swappable else {
        return vec![id];
    };
    let (kind, factions) = (main_type(view), factions(view));
    let shared = slot.links.iter().filter(|l| {
        refit.slots.get(l).is_some_and(|s| {
            swap.connected
                .iter()
                .any(|c| s.tags.iter().any(|t| same(t, &c.tag)))
        })
    });
    for shared in shared {
        for (other, s) in &refit.slots {
            if *other != id
                && s.links.contains(shared)
                && item(s.prefab).is_some_and(|p| {
                    fits(
                        p,
                        &s.marks,
                        own,
                        Some(&swap.replacement_on_uninstall),
                        &kind,
                        &factions,
                    )
                })
            {
                out.insert(*other);
            }
        }
    }
    out.into_iter().collect()
}

/// What a slot can become, in content order (§4.3 step 6), without what is
/// there or on its way.
pub fn choices(view: &RoundView<'_>, content: &RoundContent, id: i64) -> Vec<usize> {
    let Some(s) = slot(view, id) else {
        return Vec::new();
    };
    let Some(own) = content.prefabs.items.get(s.prefab) else {
        return Vec::new();
    };
    let current = s.marks.pending.as_deref().unwrap_or(&own.identifier);
    let (kind, factions) = (main_type(view), factions(view));
    content
        .prefabs
        .items
        .iter()
        .enumerate()
        .filter(|(_, p)| !same(&p.identifier, current))
        .filter(|(_, p)| fits(own, &s.marks, p, None, &kind, &factions))
        .map(|(i, _)| i)
        .collect()
}

/// A slot's item can be taken out or its exchange called off (§4.3 step 3).
pub fn can_uninstall(view: &RoundView<'_>, content: &RoundContent, id: i64) -> bool {
    let Some((s, own)) =
        slot(view, id).and_then(|s| Some((s, content.prefabs.items.get(s.prefab)?)))
    else {
        return false;
    };
    let empty = own
        .swappable
        .as_ref()
        .map_or("", |w| w.replacement_on_uninstall.as_str());
    match &s.marks.pending {
        Some(p) => !same(p, empty),
        None => !empty.is_empty(),
    }
}

/// The price of an item for one slot here (§4.6).
pub fn price(view: &RoundView<'_>, content: &RoundContent, item: usize) -> i32 {
    let base = content
        .prefabs
        .items
        .get(item)
        .and_then(|p| p.swappable.as_ref())
        .map_or(0, |s| s.price);
    (super::mechanical_cost(view, content, base) as f32 * super::shipyard_multiplier(view)) as i32
}

/// What a slot's whole group costs; 0 for what was paid once (§4.3).
pub fn cost(view: &RoundView<'_>, content: &RoundContent, id: i64, item: usize) -> i32 {
    let known = slot(view, id).is_some_and(|s| {
        s.prefab == item
            || content
                .prefabs
                .items
                .get(item)
                .is_some_and(|p| s.marks.available.iter().any(|a| same(a, &p.identifier)))
    });
    if known {
        0
    } else {
        let n = group(view, content, id).len() as i32;
        price(view, content, item).saturating_mul(n)
    }
}

/// Orders the exchange of a slot and its group (§4.4 "Swap").
pub fn swap(view: &mut RoundView<'_>, content: &RoundContent, id: i64, item: usize) -> bool {
    if !super::can_refit(view) {
        tracing::error!("nothing is exchanged while another submarine is chosen");
        return false;
    }
    let Some((s, new)) = slot(view, id).and_then(|s| Some((s, content.prefabs.items.get(item)?)))
    else {
        return false;
    };
    if s.prefab == item {
        return uninstall(view, content, id);
    }
    let shared = content.prefabs.upgrades.categories.iter().any(|c| {
        let takes = |tags: &[String]| c.items.iter().any(|i| tags.iter().any(|t| same(t, i)));
        takes(&s.tags) && takes(&new.tags)
    });
    let blocked = new
        .swappable
        .as_ref()
        .is_none_or(|w| w.is_blocked_in(&main_type(view)));
    if !shared || blocked {
        tracing::error!("\"{}\" does not go there", new.identifier);
        return false;
    }
    let members = group(view, content, id);
    let cost = cost(view, content, id, item);
    if !super::super::pay(view, content, cost) {
        tracing::error!("not enough money for \"{}\"", new.identifier);
        return false;
    }
    let to = new.identifier.clone();
    change(view, &members, content, |own, m| {
        remember(&mut m.available, own);
        if !m.available.iter().any(|a| same(a, &to)) {
            m.bought = true;
            m.available.push(to.clone());
        }
        // Its own kind again: the original keeps what was pending.
        if !same(own, &to) {
            m.pending = Some(to.clone());
        }
    });
    tracing::info!("\"{to}\" ordered for {} items, {cost} paid", members.len());
    true
}

/// Calls a pending exchange off, or orders the empty mount (§4.4 "Cancel").
/// No money comes back.
pub fn uninstall(view: &mut RoundView<'_>, content: &RoundContent, id: i64) -> bool {
    if !super::can_refit(view) {
        tracing::error!("nothing is exchanged while another submarine is chosen");
        return false;
    }
    let Some(s) = slot(view, id) else {
        return false;
    };
    let empty = content
        .prefabs
        .items
        .get(s.prefab)
        .and_then(|p| p.swappable.as_ref())
        .map(|w| w.replacement_on_uninstall.clone())
        .unwrap_or_default();
    let known = content.prefabs.item(&empty).is_some();
    if s.marks.pending.is_none() && !known {
        tracing::error!("nothing to put in the place of the item");
        return false;
    }
    let members = group(view, content, id);
    change(view, &members, content, |own, m| {
        if m.pending.take().is_none() && known {
            remember(&mut m.available, own);
            m.pending = Some(empty.clone());
        }
    });
    true
}

/// Everything that will be exchanged: the items of the round with what
/// comes in their place.
pub fn orders(refit: &Refit) -> impl Iterator<Item = (EntityId, &str)> {
    let slots = refit.slots.values();
    slots.filter_map(|s| Some((s.entity, s.marks.pending.as_deref()?)))
}

/// Carries out a client's list of exchanges on the server: what is new is
/// paid for, what is missing is called off (`net-campaign.md` §4 step 7).
pub fn carry_out(view: &mut RoundView<'_>, content: &RoundContent, wanted: &[(EntityId, String)]) {
    prepare(view, content);
    for (entity, item) in wanted {
        let slot = find(view, *entity);
        let Some((id, pending, own)) = slot else {
            continue;
        };
        if pending.as_deref().is_some_and(|p| same(p, item)) {
            continue;
        }
        let Some(new) = content.prefabs.item(item) else {
            continue;
        };
        let empty = { content.prefabs.items.get(own) }
            .and_then(|p| p.swappable.as_ref())
            .is_some_and(|w| same(&w.replacement_on_uninstall, item));
        if empty && pending.is_none() {
            uninstall(view, content, id);
        } else {
            swap(view, content, id, new);
        }
    }
    let gone: Vec<i64> = { view.session.as_deref().into_iter() }
        .flat_map(|s| s.services.refit.slots.values())
        .filter(|s| s.marks.pending.is_some() && !wanted.iter().any(|(e, _)| *e == s.entity))
        .map(|s| s.id)
        .collect();
    for id in gone {
        // The others of its group may have gone with an earlier one.
        if slot(view, id).is_some_and(|s| s.marks.pending.is_some()) {
            uninstall(view, content, id);
        }
    }
}

fn find(view: &RoundView<'_>, entity: EntityId) -> Option<(i64, Option<String>, usize)> {
    let slots = &view.session.as_deref()?.services.refit.slots;
    let slot = slots.values().find(|s| s.entity == entity)?;
    Some((slot.id, slot.marks.pending.clone(), slot.prefab))
}

/// Takes over the server's list of exchanges, paid for already.
pub fn follow(refit: &mut Refit, content: &RoundContent, orders: &[(EntityId, String)]) {
    for slot in refit.slots.values_mut() {
        let order = orders.iter().find(|(e, _)| *e == slot.entity);
        let pending = order.map(|(_, item)| item.clone());
        if pending == slot.marks.pending {
            continue;
        }
        if let (Some(item), Some(own)) = (&pending, content.prefabs.items.get(slot.prefab)) {
            remember(&mut slot.marks.available, &own.identifier);
            if !slot.marks.available.iter().any(|a| same(a, item)) {
                slot.marks.bought = true;
                slot.marks.available.push(item.clone());
            }
        }
        slot.marks.pending = pending;
        slot.changed = true;
    }
}

fn remember(list: &mut Vec<String>, id: &str) {
    if !list.iter().any(|a| same(a, id)) {
        list.push(id.to_owned());
    }
}

fn change(
    view: &mut RoundView<'_>,
    members: &[i64],
    content: &RoundContent,
    f: impl Fn(&str, &mut Marks),
) {
    let Some(s) = view.session.as_deref_mut() else {
        return;
    };
    for id in members {
        if let Some(slot) = s.services.refit.slots.get_mut(id)
            && let Some(p) = content.prefabs.items.get(slot.prefab)
        {
            f(&p.identifier, &mut slot.marks);
            slot.changed = true;
        }
    }
}
