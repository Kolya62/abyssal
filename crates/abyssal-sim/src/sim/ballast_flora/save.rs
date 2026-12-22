// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Saving and loading a flora inside its root hull's element.
//!
//! Rules: `docs/specs/ballast-flora.md` §18 (element, load order and
//! quirks, post-load claims and links, round trip), `save-format.md` §4.3
//! (X and S value text), `growables.md` §19.2 (legacy foliage integers).
//! Unknown attributes and children are kept and written back (AGENTS.md
//! §5.1); a flora of an unknown prefab is kept verbatim.

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::ballast_flora::FloraProperties;
use abyssal_xml::{Element, format, values};
use bevy_ecs::prelude::World;

use super::{Branch, Flora, Floras, Foliage, entity, gid, rng};
use crate::EntityId;
use crate::entities::SavedFlora;

/// Saved parts Abyssal does not model, per element.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Extra {
    /// Unknown attributes of `BallastFloraBehavior`.
    attrs: Vec<(String, String)>,
    /// Unknown children of `BallastFloraBehavior`.
    children: Vec<Element>,
    /// Per branch id: unknown attributes, unknown children, and the
    /// unknown attributes of `FlowerConfig` and `LeafConfig`.
    branches: HashMap<i32, BranchExtra>,
    /// Per claimed item id: unknown attributes of `ClaimedTarget`.
    targets: HashMap<u16, Vec<(String, String)>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct BranchExtra {
    attrs: Vec<(String, String)>,
    children: Vec<Element>,
    flower: Vec<(String, String)>,
    leaf: Vec<(String, String)>,
}

/// Saved elements of floras whose prefab is unknown, by hull.
#[derive(bevy_ecs::prelude::Resource, Debug, Default)]
pub(super) struct KeptFloras(pub HashMap<EntityId, Element>);

const BRANCH_ATTRS: [&str; 13] = [
    "pos",
    "id",
    "isroot",
    "isrootgrowth",
    "health",
    "maxhealth",
    "sides",
    "blockedsides",
    "tile",
    "claimed",
    "parentbranch",
    "flowerconfig",
    "leafconfig",
];
const FOLIAGE_ATTRS: [&str; 3] = ["variant", "rotation", "scale"];

fn known(list: &[&str], name: &str) -> bool {
    list.iter().any(|n| n.eq_ignore_ascii_case(name))
}

fn unknown_attrs(el: &Element, list: &[&str]) -> Vec<(String, String)> {
    el.attributes
        .iter()
        .filter(|(n, _)| !known(list, n))
        .cloned()
        .collect()
}

fn attr_f32(el: &Element, name: &str, default: f32) -> f32 {
    el.attr(name)
        .and_then(|v| format::parse_float_any(v.trim()))
        .unwrap_or(default)
}

fn attr_i32(el: &Element, name: &str, default: i32) -> i32 {
    el.attr(name)
        .and_then(|v| values::parse_i32(v).ok())
        .unwrap_or(default)
}

fn attr_bool(el: &Element, name: &str) -> bool {
    el.attr(name)
        .is_some_and(|v| values::parse_bool(v).unwrap_or(false))
}

fn attr_vec2(el: &Element, name: &str) -> [f32; 2] {
    el.attr(name)
        .and_then(|v| values::parse_vec2(v).ok())
        .unwrap_or([0.0; 2])
}

/// `growables.md` §19.2 step 1: a legacy foliage integer.
fn legacy_foliage(v: i32) -> Foliage {
    let variant = (v & 0xF) - 1;
    let scale = ((v >> 4) & 0xF) as f32 / 10.0;
    let rotation = (((v >> 8) & 0xF) as f32 / 10.0 * std::f32::consts::TAU).to_degrees();
    Foliage {
        variant,
        rotation,
        scale,
    }
}

fn foliage_of(el: Option<&Element>) -> (Foliage, Vec<(String, String)>) {
    let Some(el) = el else {
        return (Foliage::default(), Vec::new());
    };
    (
        Foliage {
            variant: attr_i32(el, "variant", -1),
            rotation: attr_f32(el, "rotation", 0.0),
            scale: attr_f32(el, "scale", 1.0),
        },
        unknown_attrs(el, &FOLIAGE_ATTRS),
    )
}

/// §18.3–§18.4 for every loaded hull with a saved flora.
pub(super) fn load_all(world: &mut World, records: &crate::World) {
    let mut kept = KeptFloras::default();
    for sub in &records.submarines {
        for e in &sub.entities {
            let crate::EntityKind::Hull(h) = &e.kind else {
                continue;
            };
            let Some(saved) = &h.ballast_flora else {
                continue;
            };
            if !load(world, e.id, saved) {
                kept.0.insert(e.id, saved.element.clone());
            }
        }
    }
    world.insert_resource(kept);
    let hulls = super::root_hulls(world);
    for h in hulls {
        super::with_flora(world, h, post_load);
    }
}

/// §18.3: creates the flora of one hull; false when the prefab is unknown.
fn load(world: &mut World, hull_id: EntityId, saved: &SavedFlora) -> bool {
    let el = &saved.element;
    let Some(hull) = entity(world, hull_id) else {
        return false;
    };
    let identifier = el.attr("identifier").unwrap_or("").trim().to_owned();
    let Some(index) = world.resource::<Floras>().prefabs.index(&identifier) else {
        tracing::warn!(
            "hull {}: unknown ballast flora \"{identifier}\" kept as saved",
            hull_id.0
        );
        return false;
    };
    let Some(mut f) = super::infect::create(world, index, hull, [0.0; 2]) else {
        return false;
    };
    // 1.
    f.props = FloraProperties::from_element(el);
    f.offset = attr_vec2(el, "offset");
    f.extra.attrs = el
        .attributes
        .iter()
        .filter(|(n, _)| {
            !n.eq_ignore_ascii_case("identifier")
                && !n.eq_ignore_ascii_case("offset")
                && FloraProperties::index_of(n).is_none()
        })
        .cloned()
        .collect();
    let remap = |raw: i64| {
        saved
            .ids
            .iter()
            .find(|(k, _)| *k == raw)
            .map_or(EntityId::NULL, |(_, v)| *v)
    };
    // 2.
    let mut parents: Vec<(usize, i32)> = Vec::new();
    for child in &el.children {
        if child.is("branch") {
            let position = attr_vec2(child, "pos");
            let (flower, leaf, fx, lx) =
                if child.attr("flowerconfig").is_some() && child.attr("leafconfig").is_some() {
                    (
                        legacy_foliage(attr_i32(child, "flowerconfig", 0)),
                        legacy_foliage(attr_i32(child, "leafconfig", 0)),
                        Vec::new(),
                        Vec::new(),
                    )
                } else {
                    let (fl, fx) = foliage_of(child.child("flowerconfig"));
                    let (lf, lx) = foliage_of(child.child("leafconfig"));
                    (fl, lf, fx, lx)
                };
            let tile = u8::try_from(attr_i32(child, "tile", 0) & 0xF).unwrap_or(0);
            let mut b = Branch::new(rng(world), position, tile);
            b.flower = flower;
            b.leaf = leaf;
            b.id = attr_i32(child, "id", 0);
            // Matches original behaviour: health is set while the max is
            // still the constructor's 100 (§18.3, §22 item 3).
            b.set_health(attr_f32(child, "health", 0.0));
            b.max_health = attr_f32(child, "maxhealth", 0.0);
            b.connected = (attr_i32(child, "sides", 0) & 0xF) as u8;
            b.blocked = (attr_i32(child, "blockedsides", 0) & 0xF) as u8;
            b.is_root = attr_bool(child, "isroot");
            b.is_root_growth = attr_bool(child, "isrootgrowth");
            let claimed = child
                .attr("claimed")
                .and_then(|v| v.trim().parse::<i64>().ok())
                .unwrap_or(-1);
            if claimed > -1 {
                b.pending_claim = Some(remap(claimed));
            }
            let attrs = unknown_attrs(child, &BRANCH_ATTRS);
            let children: Vec<Element> = child
                .children
                .iter()
                .filter(|c| !c.is("flowerconfig") && !c.is("leafconfig"))
                .cloned()
                .collect();
            if !attrs.is_empty() || !children.is_empty() || !fx.is_empty() || !lx.is_empty() {
                f.extra.branches.insert(
                    b.id,
                    BranchExtra {
                        attrs,
                        children,
                        flower: fx,
                        leaf: lx,
                    },
                );
            }
            let i = f.arena.len();
            if b.is_root {
                f.root = Some(i);
            }
            let parent = attr_i32(child, "parentbranch", -1);
            if parent > -1 {
                parents.push((i, parent));
            }
            f.arena.push(b);
            f.list.push(i);
        } else if child.is("claimedtarget") {
            let raw = child
                .attr("id")
                .and_then(|v| v.trim().parse::<i64>().ok())
                .unwrap_or(0);
            if raw > 0 {
                let id = remap(raw);
                f.pending_targets
                    .push((id, attr_i32(child, "branchid", -1)));
                let extra = unknown_attrs(child, &["id", "branchid"]);
                if !extra.is_empty() {
                    f.extra.targets.insert(id.0, extra);
                }
            }
        } else {
            f.extra.children.push(child.clone());
        }
    }
    // 3.
    for (i, parent_id) in parents {
        match f.by_id(parent_id) {
            Some(p) => {
                f.arena[i].parent = Some(p);
                f.arena[i].depth = f.arena[p].depth + 1;
            }
            None => tracing::warn!(
                "ballast flora in hull {}: parent branch {parent_id} not found",
                hull_id.0
            ),
        }
    }
    // 4.
    if f.root.is_none() {
        for &i in &f.list {
            f.arena[i].disconnected = true;
        }
    } else {
        super::damage::propagate_disconnection(&mut f);
    }
    world.resource_mut::<Floras>().list.push(f);
    true
}

/// §18.4: claims, current hulls, links without parent, bodies.
fn post_load(world: &mut World, f: &mut Flora) {
    for (id, branch_id) in std::mem::take(&mut f.pending_targets) {
        match entity(world, id).filter(|&e| world.get::<crate::sim::ItemRef>(e).is_some()) {
            Some(item) => {
                let b = f.by_id(branch_id);
                super::targets::claim(world, f, item, b);
            }
            None => tracing::error!("ballast flora: claimed target {} is not an item", id.0),
        }
    }
    let o = super::origin(world, f);
    for k in 0..f.list.len() {
        let i = f.list[k];
        let p = o.world_of(f.arena[i].position);
        f.arena[i].hull = crate::sim::repair_tool::ray::hull_at_world(world, p, Some(f.hull));
        if let Some(id) = f.arena[i].pending_claim.take() {
            match entity(world, id) {
                Some(item) => f.arena[i].claimed = Some(item),
                None => tracing::error!("ballast flora: claimed item {} not found", id.0),
            }
        }
        super::growth::link(f, i, None);
        super::growth::create_body(world, f, i);
    }
}

/// §18.2: the element of the hull's flora.
pub(super) fn save_hull(world: &World, hull: EntityId) -> Option<Element> {
    let floras = world.get_resource::<Floras>()?;
    let Some(f) = floras.list.iter().find(|f| f.hull_id == hull) else {
        return world
            .get_resource::<KeptFloras>()
            .and_then(|k| k.0.get(&hull).cloned());
    };
    Some(save(world, floras, f))
}

fn vec_s(v: [f32; 2]) -> String {
    format!("{},{}", format::float_s(v[0]), format::float_s(v[1]))
}

fn foliage_element(name: &str, c: &Foliage, extra: &[(String, String)]) -> Element {
    let mut attributes = vec![
        ("variant".to_owned(), c.variant.to_string()),
        ("rotation".to_owned(), format::float_x(c.rotation)),
        ("scale".to_owned(), format::float_x(c.scale)),
    ];
    attributes.extend(extra.iter().cloned());
    Element {
        name: name.to_owned(),
        attributes,
        ..Element::default()
    }
}

fn save(world: &World, floras: &Floras, f: &Flora) -> Element {
    let mut attributes = vec![
        ("identifier".to_owned(), f.prefab.identifier.clone()),
        ("offset".to_owned(), vec_s(f.offset)),
    ];
    attributes.extend(f.props.saved_attributes());
    attributes.extend(f.extra.attrs.iter().cloned());
    let mut children = Vec::new();
    for b in f.branches() {
        let extra = f.extra.branches.get(&b.id);
        let mut a = vec![
            ("pos".to_owned(), vec_s(b.position)),
            ("ID".to_owned(), b.id.to_string()),
            ("isroot".to_owned(), format::bool_x(b.is_root).to_owned()),
            (
                "isrootgrowth".to_owned(),
                format::bool_x(b.is_root_growth).to_owned(),
            ),
            ("health".to_owned(), format::float_s(b.health())),
            ("maxhealth".to_owned(), format::float_s(b.max_health)),
            ("sides".to_owned(), b.connected.to_string()),
            ("blockedsides".to_owned(), b.blocked.to_string()),
            ("tile".to_owned(), b.tile.to_string()),
        ];
        if let Some(id) = b.claimed.and_then(|e| gid(world, e)).or(b.pending_claim) {
            a.push(("claimed".to_owned(), id.0.to_string()));
        }
        if let Some(p) = b.parent.filter(|&p| !f.arena[p].removed) {
            a.push(("parentbranch".to_owned(), f.arena[p].id.to_string()));
        }
        let mut c = vec![
            foliage_element(
                "FlowerConfig",
                &b.flower,
                extra.map_or(&[][..], |x| &x.flower),
            ),
            foliage_element("LeafConfig", &b.leaf, extra.map_or(&[][..], |x| &x.leaf)),
        ];
        if let Some(x) = extra {
            a.extend(x.attrs.iter().cloned());
            c.extend(x.children.iter().cloned());
        }
        children.push(Element {
            name: "Branch".to_owned(),
            attributes: a,
            children: c,
            ..Element::default()
        });
    }
    for &item in &f.claimed {
        let Some(id) = gid(world, item) else { continue };
        let Some(branch) = floras.infectors.get(&item).and_then(|(_, b)| *b) else {
            tracing::error!("ballast flora: claimed item {} has no infector", id.0);
            continue;
        };
        let mut a = vec![
            ("id".to_owned(), id.0.to_string()),
            ("branchId".to_owned(), f.arena[branch].id.to_string()),
        ];
        if let Some(x) = f.extra.targets.get(&id.0) {
            a.extend(x.iter().cloned());
        }
        children.push(Element {
            name: "ClaimedTarget".to_owned(),
            attributes: a,
            ..Element::default()
        });
    }
    children.extend(f.extra.children.iter().cloned());
    Element {
        name: "BallastFloraBehavior".to_owned(),
        attributes,
        children,
        ..Element::default()
    }
}
