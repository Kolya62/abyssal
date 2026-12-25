// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The `store` and `lifetimestock` children of a saved `location`.
//!
//! Rules: `docs/specs/store.md` §11, `docs/specs/campaign-map.md` §13.2,
//! §13.5. Unknown attributes and children are written back; known children
//! are cut out when reading and written into their places again.

use abyssal_xml::lossless::RawNode;
use abyssal_xml::{RawDocument, RawElement, values};

use super::id_eq;
use super::model::{LifetimeStock, LocationStores, StockEntry, StoreRecord};

fn text(el: &RawElement, name: &str) -> Option<String> {
    el.attr(name)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn int(el: &RawElement, name: &str, default: i32) -> i32 {
    el.attr(name)
        .map(|v| values::parse_i32(v).unwrap_or(default))
        .unwrap_or(default)
}

/// Cuts the children `known` selects, leaving holes; returns them.
fn cut(el: &mut RawElement, known: impl Fn(&RawElement) -> bool) -> Vec<RawElement> {
    let slots: Vec<usize> = el
        .elements()
        .filter(|(_, e)| known(e))
        .map(|(i, _)| i)
        .collect();
    slots
        .into_iter()
        .filter_map(|i| el.take_element(i))
        .collect()
}

/// Fills the holes of `el` with `fresh` in order; extra elements go after
/// the last filled hole (or at the end); unused holes are dropped.
pub(crate) fn fill(el: &mut RawElement, fresh: Vec<RawElement>) {
    let holes: Vec<usize> = el
        .children()
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(&c.node, RawNode::Element(e) if e.is_hole()))
        .map(|(i, _)| i)
        .collect();
    let mut fresh = fresh.into_iter();
    let mut last = None;
    for h in holes {
        let Some(f) = fresh.next() else { break };
        el.fill(h, f);
        last = Some(h);
    }
    let pos = last.map_or(el.children().len(), |h| h + 1);
    for (k, f) in fresh.enumerate() {
        el.insert(pos + k, f);
    }
    el.drop_holes();
}

fn item_ids(el: &RawElement) -> Vec<String> {
    el.elements()
        .map(|(_, e)| e)
        .filter(|e| e.is("item"))
        .filter_map(|e| text(e, "id"))
        .collect()
}

fn read_store(
    el: &RawElement,
    initial_balance: i32,
    legacy_steps: Option<i32>,
) -> Option<StoreRecord> {
    let key = text(el, "identifier")?;
    let mut source = el.clone();
    let known = cut(&mut source, |e| {
        e.is("stock") || e.is("dailyspecials") || e.is("requestedgoods")
    });
    let mut r = StoreRecord::new(&key, int(el, "balance", initial_balance));
    r.merchant_faction = el.attr("merchantfaction").unwrap_or("").trim().to_owned();
    r.price_modifier = int(el, "pricemodifier", 0);
    r.steps_since_specials_updated = match el.attr("stepssincespecialsupdated") {
        Some(_) => int(el, "stepssincespecialsupdated", 0),
        None => legacy_steps.unwrap_or(0),
    };
    r.custom_store_type = text(el, "customstoretype");
    for c in &known {
        if c.is("stock") {
            let qty = int(c, "qty", 0);
            if let Some(id) = text(c, "id")
                && qty >= 1
            {
                r.stock.push(StockEntry {
                    item: id,
                    quantity: qty,
                });
            }
        } else if c.is("dailyspecials") {
            r.daily_specials.extend(item_ids(c));
        } else if c.is("requestedgoods") {
            r.requested_goods.extend(item_ids(c));
        }
    }
    r.source = Some(source);
    Some(r)
}

/// The stores of a location as one XML element `stores` without line breaks
/// (`net-campaign.md` §5).
pub fn stores_to_xml(stores: &LocationStores) -> String {
    let mut root = RawElement::new("stores");
    for el in write_location_stores(stores) {
        root.push(el);
    }
    let doc = RawDocument {
        prolog: String::new(),
        root,
        epilog: String::new(),
        newline: "\n".to_owned(),
        indent: String::new(),
    };
    doc.write().lines().map(str::trim).collect()
}

/// Reads what [`stores_to_xml`] or the original wrote. `known`: the stores of
/// the location so far, for what is not saved.
pub fn stores_from_xml(
    xml: &str,
    known: &LocationStores,
    initial_balance: i32,
) -> Result<LocationStores, String> {
    let doc = RawDocument::parse_bytes(xml.as_bytes()).map_err(|e| e.to_string())?;
    let all = |name| -> Vec<RawElement> {
        let children = doc.root.elements().map(|(_, e)| e);
        children.filter(|e| e.is(name)).cloned().collect()
    };
    let mut issues = Vec::new();
    let read = read_location_stores(
        &all("store"),
        &all("lifetimestock"),
        initial_balance,
        None,
        &mut issues,
    );
    for issue in issues {
        tracing::warn!("the server's stores: {issue}");
    }
    let mut out = LocationStores {
        records: read.records,
        lifetime: read.lifetime,
        ..known.clone()
    };
    for r in out.records.iter_mut().flatten() {
        if let Some(old) = known.get(&r.key) {
            r.merchant_faction.clone_from(&old.merchant_faction);
        }
    }
    Ok(out)
}

/// Reads a location's stores from its `store` and `lifetimestock`
/// children (cut out of the location element by the map loader).
/// `legacy_steps` is the location's own `StepsSinceSpecialsUpdated` of old
/// saves. Problems go to `issues`.
pub fn read_location_stores(
    store_elements: &[RawElement],
    lifetime_elements: &[RawElement],
    initial_balance: i32,
    legacy_steps: Option<i32>,
    issues: &mut Vec<String>,
) -> LocationStores {
    let mut out = LocationStores::default();
    if let Some(l) = lifetime_elements.first() {
        let mut lifetime = LifetimeStock::default();
        for s in l.elements().map(|(_, e)| e).filter(|e| e.is("store")) {
            let Some(key) = text(s, "identifier") else {
                continue;
            };
            for i in s.elements().map(|(_, e)| e).filter(|e| e.is("item")) {
                if let Some(id) = text(i, "id") {
                    lifetime.set(&key, &id, int(i, "left", 0));
                }
            }
        }
        let mut source = l.clone();
        cut(&mut source, |e| e.is("store"));
        lifetime.source = Some(source);
        out.lifetime = lifetime;
    }
    if store_elements.is_empty() {
        return out;
    }
    let mut records: Vec<StoreRecord> = Vec::new();
    for el in store_elements {
        let Some(r) = read_store(el, initial_balance, legacy_steps) else {
            continue;
        };
        if records.iter().any(|x| id_eq(&x.key, &r.key)) {
            issues.push(format!("duplicate store \"{}\"; the first is kept", r.key));
            continue;
        }
        if !out.keys.iter().any(|k| id_eq(k, &r.key)) {
            out.keys.push(r.key.clone());
        }
        records.push(r);
    }
    out.records = Some(records);
    out.loaded_from_save = true;
    out
}

fn write_store(r: &StoreRecord) -> RawElement {
    let mut el = r.source.clone().unwrap_or_else(|| RawElement::new("store"));
    el.set_attr("Identifier", r.key.as_str());
    el.set_attr("MerchantFaction", r.merchant_faction.as_str());
    el.set_attr("Balance", r.balance.to_string());
    el.set_attr("PriceModifier", r.price_modifier.to_string());
    el.set_attr(
        "StepsSinceSpecialsUpdated",
        r.steps_since_specials_updated.to_string(),
    );
    match &r.custom_store_type {
        Some(t) => el.set_attr("CustomStoreType", t.as_str()),
        None => {
            el.remove_attr("CustomStoreType");
        }
    }
    let mut fresh: Vec<RawElement> = r
        .stock
        .iter()
        .map(|s| {
            let mut e = RawElement::new("stock");
            e.set_attr("id", s.item.as_str());
            e.set_attr("qty", s.quantity.to_string());
            e
        })
        .collect();
    for (name, list) in [
        ("dailyspecials", &r.daily_specials),
        ("requestedgoods", &r.requested_goods),
    ] {
        if list.is_empty() {
            continue;
        }
        let mut e = RawElement::new(name);
        for id in list {
            let mut i = RawElement::new("item");
            i.set_attr("id", id.as_str());
            e.push(i);
        }
        fresh.push(e);
    }
    fill(&mut el, fresh);
    el
}

/// The `store` elements (in record order) and the `lifetimestock`
/// element (if any) of a location, in write order.
pub fn write_location_stores(stores: &LocationStores) -> Vec<RawElement> {
    let mut out: Vec<RawElement> = stores.records().iter().map(write_store).collect();
    if !stores.lifetime.is_empty() {
        let mut el = stores
            .lifetime
            .source
            .clone()
            .unwrap_or_else(|| RawElement::new("lifetimestock"));
        let fresh = stores
            .lifetime
            .stores
            .iter()
            .filter(|(_, items)| !items.is_empty())
            .map(|(key, items)| {
                let mut s = RawElement::new("store");
                s.set_attr("identifier", key.as_str());
                for (id, left) in items {
                    let mut i = RawElement::new("item");
                    i.set_attr("id", id.as_str());
                    i.set_attr("left", left.to_string());
                    s.push(i);
                }
                s
            })
            .collect();
        fill(&mut el, fresh);
        out.push(el);
    }
    out
}
