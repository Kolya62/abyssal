// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Refits in the submarine's document: upgrade levels set on everything
//! they apply to, exchanged items, and the marks of an exchange that waits
//! for the next journey.
//!
//! Rules: `docs/specs/upgrades.md` §3.2, §7.3–§7.6, §13.3, §13.4;
//! `docs/specs/submarine-format.md` §3.3, §3.3.2.
//!
//! The original changes the loaded entities and writes them with the next
//! save; here the document changes before it is loaded, which leaves the
//! same submarine and the same file. An upgrade without stored original
//! values takes the item's own as the originals when it loads (§7.5).

use abyssal_core::collections::{HashMap, HashSet};
use std::collections::{BTreeMap, BTreeSet};

use abyssal_content::prefabs::swap::SwappableItem;
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_sim::upgrades::{SubContext, category_accepts, item_admits};
use abyssal_xml::{RawElement, values};

/// The level of a module in one of its categories (indices into the
/// content).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    /// Category.
    pub category: usize,
    /// Module.
    pub module: usize,
    /// Level.
    pub level: i32,
    /// The tier changes talents made for it: its own and the general one.
    pub tiers: (i32, i32),
}

/// Component properties that belong to the item, not to its kind: they
/// survive an exchange.
const KEPT: &[(&str, &[&str])] = &[
    (
        "Turret",
        &[
            "BaseRotation",
            "RotationLimits",
            "RotationSpeedHighSkill",
            "HudTint",
            "AutoOperate",
            "AllowAutoOperateWithWiring",
            "RandomAimAmount",
            "RandomAimMinTime",
            "RandomAimMaxTime",
            "RandomMovement",
            "AimDelay",
            "TargetCharacters",
            "TargetMonsters",
            "TargetHumans",
            "TargetSubmarines",
            "TargetItems",
            "FriendlyTag",
            "FriendlyTeamType",
        ],
    ),
    (
        "LightComponent",
        &[
            "Range",
            "IsOn",
            "LightColor",
            "CastShadows",
            "DrawBehindSubs",
        ],
    ),
    (
        "Controller",
        &["Output", "FalseOutput", "State", "IsToggle"],
    ),
    ("ConnectionPanel", &["Locked"]),
    ("ItemContainer", &["contained", "ExtraStackSize"]),
    ("OxygenGenerator", &["GeneratedAmount"]),
    ("Pump", &["MaxFlow", "Disabled", "IsOn"]),
    ("Reactor", &["MaxPowerOutput"]),
    ("Sonar", &["UseMineralScanner", "Zoom"]),
    ("Engine", &["RotationAffectsThrustDirection"]),
];
/// Those of every component.
const KEPT_ALWAYS: [&str; 2] = ["ManuallySelectedSound", "IgnoreSignals"];
/// Children of an item element that are no components.
const NO_COMPONENT: [&str; 3] = ["Upgrade", "ItemStats", "PreviousSwapState"];

fn kept(component: &str, attribute: &str) -> bool {
    KEPT_ALWAYS
        .iter()
        .chain(
            KEPT.iter()
                .filter(|(c, _)| *c == component)
                .flat_map(|(_, a)| a.iter()),
        )
        .any(|a| a.eq_ignore_ascii_case(attribute))
}

fn is_component(el: &RawElement) -> bool {
    !NO_COMPONENT.iter().any(|n| el.is(n))
}

fn int(el: &RawElement, name: &str) -> Option<i64> {
    el.attr(name)?.trim().parse().ok()
}

fn float(el: &RawElement, name: &str) -> Option<f32> {
    values::parse_f32(el.attr(name)?).ok()
}

/// A list of identifiers in an attribute.
pub(super) fn ids(el: &RawElement, name: &str) -> Vec<String> {
    values::identifier_list(el.attr(name).unwrap_or(""))
        .map(str::to_owned)
        .collect()
}

/// The prefab of an item element.
pub(super) fn prefab<'a>(el: &RawElement, prefabs: &'a MapPrefabs) -> Option<&'a ItemPrefab> {
    let id = el.attr("identifier").filter(|i| !i.trim().is_empty());
    let i = prefabs.item(id.or_else(|| el.attr("name"))?)?;
    prefabs.items.get(i).map(|p| &**p)
}

fn sub_type(root: &RawElement) -> &str {
    root.attr("type").unwrap_or("Player")
}

/// Changes every matching child element of `el` in place.
fn each(el: &mut RawElement, mut f: impl FnMut(&mut RawElement)) {
    for child in el.children_mut() {
        if let abyssal_xml::lossless::RawNode::Element(e) = &mut child.node
            && !e.is_hole()
        {
            f(e);
        }
    }
}

// ---- upgrade levels --------------------------------------------------------------------------

/// Sets the upgrades of a submarine and those linked to it to `levels`
/// (§13.3 "Sanity check"). Returns how many entities changed.
pub fn set_levels(root: &mut RawElement, levels: &[Level], prefabs: &MapPrefabs) -> usize {
    let sub = SubContext::from_root(&attributes_of(root));
    let mut changed = 0;
    each(root, |el| {
        if el.is("LinkedSubmarine") {
            if el.attr("location").is_some() {
                changed += set_levels(el, levels, prefabs);
            }
            return;
        }
        let wall = el.is("Structure")
            && prefabs
                .structure(el.attr("identifier").unwrap_or(""))
                .and_then(|i| prefabs.structures.get(i))
                .is_some_and(|p| p.body);
        let item = el.is("Item").then(|| prefab(el, prefabs)).flatten();
        if !wall && item.is_none() {
            return;
        }
        let disallowed = el.attr("disallowedupgrades").map(|v| {
            values::identifier_list(v)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        });
        let mut touched = false;
        for l in levels {
            let (Some(c), Some(m)) = (
                prefabs.upgrades.categories.get(l.category),
                prefabs.upgrades.modules.get(l.module),
            ) else {
                continue;
            };
            let most = m.max_level_for(sub.tier, sub.class, l.tiers.0, l.tiers.1);
            let level = l.level.min(most);
            let applies = most > 0
                && match item {
                    None => c.wall && prefabs.upgrades.is_wall_module(m),
                    Some(p) => {
                        category_accepts(c, p)
                            && item_admits(
                                &prefabs.upgrades,
                                m,
                                p,
                                disallowed.as_deref(),
                                Some(sub),
                            )
                    }
                };
            if applies && level != 0 {
                touched |= set_level(el, &m.identifier, level);
            }
        }
        changed += usize::from(touched);
    });
    changed
}

/// The root's attributes as the readers of a parsed file take them.
fn attributes_of(root: &RawElement) -> abyssal_xml::Element {
    let mut e = RawElement::new(root.name());
    for a in root.attrs() {
        e.set_attr(&a.name, a.value());
    }
    e.to_element()
}

fn set_level(el: &mut RawElement, module: &str, level: i32) -> bool {
    let mut found = None;
    each(el, |c| {
        if found.is_none()
            && c.is("Upgrade")
            && c.attr("identifier")
                .is_some_and(|i| i.trim().eq_ignore_ascii_case(module))
        {
            let old = c
                .attr("level")
                .map_or(1, |v| values::parse_i32(v).unwrap_or(0));
            if old != level {
                c.set_attr("level", level.to_string());
            }
            found = Some(old != level);
        }
    });
    found.unwrap_or_else(|| {
        let mut u = RawElement::new("Upgrade");
        u.set_attr("identifier", module);
        u.set_attr("level", level.to_string());
        el.push(u);
        true
    })
}

// ---- marking an exchange ---------------------------------------------------------------------

/// What an item of the document is to become.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Marks {
    /// The item it becomes; `None`: nothing pending.
    pub pending: Option<String>,
    /// What it can become without paying again.
    pub available: Vec<String>,
    /// The pending one was bought just now.
    pub bought: bool,
}

/// How the items of a submarine are joined.
struct Net {
    /// Position of every item by id.
    items: HashMap<i64, usize>,
    /// Linked items, both ways.
    links: BTreeMap<i64, BTreeSet<i64>>,
    /// Per item: connection name and wire.
    panels: BTreeMap<i64, Vec<(String, i64)>>,
    /// Per wire: item and connection name.
    wires: HashMap<i64, Vec<(i64, String)>>,
}

impl Net {
    fn read(root: &RawElement) -> Self {
        let mut net = Self {
            items: HashMap::default(),
            links: BTreeMap::new(),
            panels: BTreeMap::new(),
            wires: HashMap::default(),
        };
        for (at, el) in root.elements() {
            let Some(id) = el.is("Item").then(|| int(el, "ID")).flatten() else {
                continue;
            };
            net.items.insert(id, at);
            for other in ids(el, "linked").iter().filter_map(|v| v.parse().ok()) {
                net.links.entry(id).or_default().insert(other);
                net.links.entry(other).or_default().insert(id);
            }
            for (_, c) in el
                .elements()
                .filter(|(_, c)| c.is("ConnectionPanel"))
                .flat_map(|(_, p)| p.elements())
            {
                let name = c.attr("name").unwrap_or("").to_ascii_lowercase();
                for wire in c
                    .elements()
                    .filter(|(_, l)| l.is("link"))
                    .filter_map(|(_, l)| int(l, "w"))
                {
                    net.panels.entry(id).or_default().push((name.clone(), wire));
                    net.wires.entry(wire).or_default().push((id, name.clone()));
                }
            }
        }
        net
    }

    /// Everything an item's wires lead to, through the in and out ends of
    /// what lies between.
    fn wired(&self, from: i64) -> Vec<i64> {
        let mut out = Vec::new();
        let mut open: Vec<(i64, String)> = self
            .panels
            .get(&from)
            .into_iter()
            .flatten()
            .map(|(n, _)| (from, n.clone()))
            .collect();
        let mut seen: HashSet<(i64, String)> = open.iter().cloned().collect();
        while let Some((item, name)) = open.pop() {
            let wires = self
                .panels
                .get(&item)
                .into_iter()
                .flatten()
                .filter(|(n, _)| *n == name)
                .map(|(_, w)| w);
            for end in wires.filter_map(|w| self.wires.get(w)).flatten() {
                if end.0 == item {
                    continue;
                }
                if !out.contains(&end.0) {
                    out.push(end.0);
                }
                let through = if end.1.contains("_in") {
                    end.1.replacen("_in", "_out", 1)
                } else {
                    end.1.replacen("_out", "_in", 1)
                };
                let next = (end.0, through);
                if next.1 != end.1 && seen.insert(next.clone()) {
                    open.push(next);
                }
            }
        }
        out
    }
}

/// Tag of what feeds a turret: found by its link only.
const AMMO_SOURCE: &str = "turretammosource";

/// Everything that is exchanged with an item: (id, what it becomes).
fn connected(
    root: &RawElement,
    net: &Net,
    id: i64,
    to: &SwappableItem,
    prefabs: &MapPrefabs,
) -> Vec<(i64, String)> {
    let tagged = |other: i64, tag: &str| {
        net.items
            .get(&other)
            .and_then(|at| root.elements().find(|(i, _)| i == at))
            .is_some_and(|(_, el)| has_tag(el, tag, prefabs))
    };
    let mut out: Vec<(i64, String)> = Vec::new();
    for c in &to.connected {
        if prefabs.item(&c.swap_to).is_none() {
            continue;
        }
        let mut near: Vec<i64> = net.links.get(&id).into_iter().flatten().copied().collect();
        if !c.tag.eq_ignore_ascii_case(AMMO_SOURCE) {
            near.extend(net.wired(id));
        }
        for other in near {
            if other != id && tagged(other, &c.tag) && !out.iter().any(|(o, _)| *o == other) {
                out.push((other, c.swap_to.clone()));
            }
        }
    }
    out
}

/// The item has a tag of its own or, without any, of its prefab.
pub(super) fn has_tag(el: &RawElement, tag: &str, prefabs: &MapPrefabs) -> bool {
    match el.attr("tags") {
        Some(own) => own.split(',').any(|t| t.trim().eq_ignore_ascii_case(tag)),
        None => {
            prefab(el, prefabs).is_some_and(|p| p.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)))
        }
    }
}

/// The original values of upgraded properties: (component, property) and
/// the value (§13.4: the first upgrade that has one wins).
fn originals(el: &RawElement) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    for (_, u) in el.elements().filter(|(_, c)| c.is("Upgrade")) {
        for (_, component) in u.elements() {
            for (_, property) in component.elements() {
                let known = out.iter().any(|(c, p, _)| {
                    c == component.name() && p.eq_ignore_ascii_case(property.name())
                });
                if let Some(v) = property.attr("value").filter(|_| !known) {
                    out.push((
                        component.name().to_owned(),
                        property.name().to_owned(),
                        v.to_owned(),
                    ));
                }
            }
        }
    }
    out
}

/// A component without what upgrades did to it.
fn without_upgrades(
    component: &RawElement,
    originals: &[(String, String, String)],
) -> Vec<(String, String)> {
    component
        .attrs()
        .iter()
        .map(|a| {
            let value = originals
                .iter()
                .find(|(c, p, _)| c == component.name() && p.eq_ignore_ascii_case(&a.name))
                .map_or_else(|| a.value(), |(_, _, v)| v.as_str());
            (a.name.clone(), value.to_owned())
        })
        .collect()
}

/// Remembers how an item is set up, for the day it comes back.
fn remember_state(el: &mut RawElement) {
    let Some(identifier) = el.attr("identifier").map(str::to_owned) else {
        return;
    };
    let before = originals(el);
    let mut state = RawElement::new("PreviousSwapState");
    state.set_attr("identifier", identifier.clone());
    let parts: Vec<(String, Vec<(String, String)>)> = el
        .elements()
        .filter(|(_, c)| is_component(c))
        .map(|(_, c)| (c.name().to_owned(), without_upgrades(c, &before)))
        .collect();
    for (name, values) in parts {
        let mut part = RawElement::new(&name);
        for (n, v) in values {
            // What it holds is not how it is set up.
            if !n.eq_ignore_ascii_case("contained") {
                part.set_attr(&n, v);
            }
        }
        state.push(part);
    }
    forget_state(el, &identifier);
    el.push(state);
}

fn forget_state(el: &mut RawElement, identifier: &str) {
    let old: Vec<usize> = el
        .elements()
        .filter(|(_, c)| {
            c.is("PreviousSwapState")
                && c.attr("identifier")
                    .is_some_and(|i| i.eq_ignore_ascii_case(identifier))
        })
        .map(|(i, _)| i)
        .collect();
    for i in old.into_iter().rev() {
        el.take_element(i);
    }
    el.drop_holes();
}

/// The marks of one item on their way into the document: what it becomes,
/// what is available to it (`None`: as it was), bought just now.
type Written = (Option<String>, Option<Vec<String>>, bool);

/// Writes the exchanges chosen this round into the document (as a save
/// does): the marks of the items themselves and of what goes with them.
pub fn write_marks(root: &mut RawElement, marks: &BTreeMap<i64, Marks>, prefabs: &MapPrefabs) {
    if marks.is_empty() {
        return;
    }
    let net = Net::read(root);
    // Later items win over earlier ones that share a loader.
    let mut all: BTreeMap<i64, Written> = BTreeMap::new();
    for (id, m) in marks {
        all.insert(
            *id,
            (m.pending.clone(), Some(m.available.clone()), m.bought),
        );
    }
    for (id, m) in marks {
        let to = m
            .pending
            .as_ref()
            .and_then(|p| prefabs.items.get(prefabs.item(p)?)?.swappable.as_ref());
        let Some(to) = to else { continue };
        for (other, becomes) in connected(root, &net, *id, to, prefabs) {
            let own = net
                .items
                .get(&other)
                .and_then(|at| root.elements().find(|(i, _)| i == at))
                .and_then(|(_, el)| el.attr("identifier").map(str::to_owned))
                .unwrap_or_default();
            let e = all.entry(other).or_default();
            e.2 = m.bought;
            if !own.eq_ignore_ascii_case(&becomes) {
                e.0 = Some(becomes);
            }
        }
    }
    each(root, |el| {
        let Some((pending, available, bought)) = el
            .is("Item")
            .then(|| int(el, "ID"))
            .flatten()
            .and_then(|id| all.get(&id))
        else {
            return;
        };
        match pending {
            Some(p) => {
                el.set_attr("pendingswap", p.clone());
                remember_state(el);
            }
            None => {
                if el.remove_attr("pendingswap")
                    && let Some(own) = el.attr("identifier").map(str::to_owned)
                {
                    forget_state(el, &own);
                }
            }
        }
        if let Some(a) = available {
            if a.is_empty() {
                el.remove_attr("availableswaps");
            } else {
                el.set_attr("availableswaps", a.join(","));
            }
        }
        if *bought {
            el.set_attr("PurchasedNewSwap", "True");
        } else {
            el.remove_attr("PurchasedNewSwap");
        }
    });
}

// ---- carrying it out -------------------------------------------------------------------------

/// What an exchanged item comes with, when that is not written into the
/// document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Supply {
    /// The id of the item it goes into, as in the document.
    pub into: i64,
    /// The identifiers, one per free slot.
    pub items: Vec<String>,
}

/// Where the things a new item comes with go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Supplies {
    /// Into the document: they are there when it is loaded.
    InDocument,
    /// Nowhere yet. In multiplayer they would shift the ids of everything
    /// loaded afterwards; the server makes them when the round runs
    /// (`net-campaign.md` §13.3).
    Later,
}

/// What [`swap_items`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Swapped {
    /// How many items were exchanged.
    pub count: usize,
    /// What still has to be put into them ([`Supplies::Later`]).
    pub later: Vec<Supply>,
}

/// Exchanges every item that waits for it.
pub fn swap_items(
    root: &mut RawElement,
    prefabs: &MapPrefabs,
    supplies: Supplies,
    issues: &mut Vec<String>,
) -> Swapped {
    let sub_type = sub_type(root).to_owned();
    let mut next = root
        .elements()
        .filter_map(|(_, e)| int(e, "ID"))
        .max()
        .unwrap_or(0);
    let mut extra = Vec::new();
    let mut done = Swapped::default();
    each(root, |el| {
        let Some(wanted) = el
            .is("Item")
            .then(|| el.attr("pendingswap"))
            .flatten()
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
        else {
            return;
        };
        let new = prefabs.item(&wanted).and_then(|i| prefabs.items.get(i));
        let (Some(old), Some(new)) = (prefab(el, prefabs), new) else {
            issues.push(format!(
                "cannot exchange \"{}\" for \"{wanted}\": unknown item",
                el.attr("identifier").unwrap_or("")
            ));
            return;
        };
        let id = int(el, "ID");
        let (made, inside) = swapped(el, old, new, (&sub_type, supplies), &mut next, prefabs);
        *el = made;
        match (supplies, id) {
            (Supplies::InDocument, _) => extra.extend(inside),
            (Supplies::Later, Some(into)) if !inside.is_empty() => done.later.push(Supply {
                into,
                items: { inside.iter() }
                    .filter_map(|e| e.attr("identifier").map(str::to_owned))
                    .collect(),
            }),
            (Supplies::Later, _) => {}
        }
        done.count += 1;
    });
    for e in extra {
        root.push(e);
    }
    done
}

/// Turns a point by an angle in radians.
fn turn(p: [f32; 2], angle: f32) -> [f32; 2] {
    let (s, c) = angle.sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}

/// Where the point that stays in place lies, from the item's centre.
fn anchor(p: &ItemPrefab, s: &SwappableItem, scale: f32, rotation: f32) -> [f32; 2] {
    let at = [
        (s.origin[0] - p.size[0] / 2.0) * scale,
        -(s.origin[1] - p.size[1] / 2.0) * scale,
    ];
    turn(at, -rotation.to_radians())
}

/// The rectangle of the exchanged item.
fn placed(el: &RawElement, old: &ItemPrefab, new: &ItemPrefab) -> [i32; 4] {
    let mut r = [0; 4];
    for (k, v) in el.attr("rect").unwrap_or("").split(',').take(4).enumerate() {
        r[k] = v.trim().parse::<f32>().map_or(0, |v| v as i32);
    }
    let old_scale = float(el, "scale").unwrap_or(new.scale);
    let ratio = old_scale / old.scale;
    let sprite = new
        .sprite
        .as_ref()
        .map(|s| [s.source[2], s.source[3]])
        .filter(|s| s[0] > 0.0 && s[1] > 0.0)
        .unwrap_or(new.size);
    let size = sprite.map(|v| (((v * new.scale) as i32) as f32 * ratio) as i32);
    let centre = [(r[0] + r[2] / 2) as f32, (r[1] - r[3] / 2) as f32];
    let mut at = [r[0], r[1]];
    if let (Some(a), Some(b)) = (&old.swappable, &new.swappable) {
        let rotation = float(el, "rotation").unwrap_or(0.0);
        let was = anchor(old, a, old_scale, rotation);
        let is = anchor(new, b, new.scale * ratio, rotation);
        let now = [(at[0] + size[0] / 2) as f32, (at[1] - size[1] / 2) as f32];
        for k in 0..2 {
            at[k] -= ((now[k] + is[k]) - (centre[k] + was[k])) as i32;
        }
    }
    [at[0], at[1], size[0], size[1]]
}

/// The element of an item after its exchange, and those of the items it
/// comes with.
fn swapped(
    el: &RawElement,
    old: &ItemPrefab,
    new: &ItemPrefab,
    (sub_type, supplies): (&str, Supplies),
    next: &mut i64,
    prefabs: &MapPrefabs,
) -> (RawElement, Vec<RawElement>) {
    let rect = placed(el, old, new);
    let mut out = RawElement::new("Item");
    out.set_attr("name", new.name.clone());
    out.set_attr("identifier", new.identifier.clone());
    for a in el.attrs() {
        // Everything else becomes the new item's own.
        let keep = [
            "ID",
            "markedfordeconstruction",
            "rotation",
            "flippedx",
            "flippedy",
            "availableswaps",
            "SpriteDepth",
            "SpriteColor",
            "AllowSwapping",
        ]
        .iter()
        .any(|k| a.name.eq_ignore_ascii_case(k))
            || a.name.to_ascii_lowercase().starts_with("linked");
        if keep {
            out.set_attr(&a.name, a.value());
        }
    }
    if new.from_override {
        out.set_attr("isoverride", "true");
    }
    out.set_attr(
        "rect",
        format!("{},{},{},{}", rect[0], rect[1], rect[2], rect[3]),
    );
    let scale = float(el, "scale").unwrap_or(new.scale) / old.scale * new.scale;
    out.set_attr("Scale", abyssal_xml::format::float_s(scale));

    // The parts: how this kind of item was set up before, then what the
    // old item hands over, then what applies in this kind of submarine.
    let before = originals(el);
    let state = el.elements().map(|(_, c)| c).find(|c| {
        c.is("PreviousSwapState")
            && c.attr("identifier")
                .is_some_and(|i| i.eq_ignore_ascii_case(&new.identifier))
    });
    let mut parts: Vec<Option<RawElement>> = new.components.iter().map(|_| None).collect();
    let slot = |parts: &[Option<RawElement>], taken: &HashSet<usize>, name: &str| {
        (0..parts.len()).find(|i| !taken.contains(i) && new.components[*i].name == name)
    };
    let mut taken = HashSet::default();
    for (_, c) in state.iter().flat_map(|s| s.elements()) {
        if let Some(i) = slot(&parts, &taken, c.name()) {
            taken.insert(i);
            parts[i] = Some(c.clone());
        }
    }
    let lights = |n: usize| {
        n == new
            .components
            .iter()
            .filter(|c| c.name == "LightComponent")
            .count()
    };
    let same_lights = lights(
        el.elements()
            .filter(|(_, c)| c.name() == "LightComponent")
            .count(),
    );
    let mut taken = HashSet::default();
    for (_, c) in el.elements().filter(|(_, c)| is_component(c)) {
        if c.name() == "LightComponent" && !same_lights {
            continue;
        }
        let Some(i) = slot(&parts, &taken, c.name()) else {
            continue;
        };
        taken.insert(i);
        let part = parts[i].get_or_insert_with(|| RawElement::new(c.name()));
        for (n, v) in without_upgrades(c, &before) {
            if kept(c.name(), &n) {
                part.set_attr(&n, v);
            }
        }
        if c.name() == "ConnectionPanel" {
            for (_, wires) in c.elements().filter(|(_, w)| !w.is("requireditem")) {
                part.push(wires.clone());
            }
        }
    }
    let swap = new.swappable.as_ref();
    if state.is_none() {
        for o in swap.into_iter().flat_map(|s| &s.overrides) {
            if !o.sub_type.eq_ignore_ascii_case(sub_type) {
                continue;
            }
            for (i, c) in new.components.iter().enumerate() {
                if c.name.eq_ignore_ascii_case(&o.component) {
                    let part = parts[i].get_or_insert_with(|| RawElement::new(&c.name));
                    for (n, v) in &o.values {
                        part.set_attr(n, v.clone());
                    }
                }
            }
        }
    }
    let bought = el
        .attr("PurchasedNewSwap")
        .is_some_and(|v| values::parse_bool(v).unwrap_or(false));
    let mut inside = Vec::new();
    if let Some(s) = swap.filter(|s| bought && !s.spawn_with.is_empty()) {
        // Without the things themselves the slots must stay free.
        let mut spare = parts.clone();
        let into = match supplies {
            Supplies::InDocument => &mut parts,
            Supplies::Later => &mut spare,
        };
        inside = fill(into, new, s, rect, next, prefabs);
    }
    for p in parts.into_iter().flatten() {
        out.push(p);
    }
    for (_, u) in el.elements().filter(|(_, c)| c.is("Upgrade")) {
        let mut bare = RawElement::new("Upgrade");
        for a in u.attrs() {
            bare.set_attr(&a.name, a.value());
        }
        out.push(bare);
    }
    for (_, c) in el.elements().filter(|(_, c)| {
        c.is("ItemStats")
            || (c.is("PreviousSwapState")
                && !c
                    .attr("identifier")
                    .is_some_and(|i| i.eq_ignore_ascii_case(&new.identifier)))
    }) {
        out.push(c.clone());
    }
    let condition = el.attr("conditionpercentage").unwrap_or("100");
    out.set_attr("conditionpercentage", condition);
    (out, inside)
}

/// Puts what a new item comes with into its free slots.
fn fill(
    parts: &mut [Option<RawElement>],
    new: &ItemPrefab,
    s: &SwappableItem,
    rect: [i32; 4],
    next: &mut i64,
    prefabs: &MapPrefabs,
) -> Vec<RawElement> {
    let Some(i) = new
        .components
        .iter()
        .position(|c| c.name == "ItemContainer")
    else {
        return Vec::new();
    };
    let capacity = new
        .inventory
        .containers
        .iter()
        .find(|c| c.component == i)
        .map_or(0, |c| c.capacity_raw.max(0) as usize);
    let part = parts[i].get_or_insert_with(|| RawElement::new("ItemContainer"));
    let mut slots: Vec<String> = part
        .attr("contained")
        .unwrap_or("")
        .split(',')
        .map(|v| v.trim().to_owned())
        .collect();
    slots.resize(capacity.max(slots.len()), String::new());
    let mut out = Vec::new();
    for id in &s.spawn_with {
        let Some(slot) = slots.iter_mut().take(capacity).find(|v| v.is_empty()) else {
            break;
        };
        let Some(p) = prefabs.item(id).and_then(|i| prefabs.items.get(i)) else {
            tracing::error!(
                "\"{}\" comes with the unknown item \"{id}\"",
                new.identifier
            );
            continue;
        };
        *next += 1;
        *slot = next.to_string();
        let size = p.size.map(|v| (v * p.scale) as i32);
        let mut e = RawElement::new("Item");
        e.set_attr("name", "");
        e.set_attr("identifier", p.identifier.clone());
        e.set_attr("ID", next.to_string());
        e.set_attr(
            "rect",
            format!("{},{},{},{}", rect[0], rect[1], size[0], size[1]),
        );
        e.set_attr("conditionpercentage", "100");
        out.push(e);
    }
    part.set_attr("contained", slots.join(","));
    out
}
