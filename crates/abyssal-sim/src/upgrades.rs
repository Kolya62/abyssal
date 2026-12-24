// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Stored submarine upgrades: building them from `<Upgrade>` elements of
//! items and structures, admission, application to the entity's
//! properties while the submarine loads, and writing them back.
//!
//! Rules: `docs/specs/upgrades.md` §3.2 (admission), §5 (modifiers), §6
//! (targets), §7 (stored upgrades, load order), §8 (setters), §9 (saving,
//! Abyssal save policy), §12 (what loading must do), §14 (edge cases).
//!
//! Design: upgrades act on the loaded **records** before the simulation is
//! built. An upgraded property is written into the record (a component
//! element attribute, `HealthMultiplier`, a wall's `MaxHealth` and
//! `CrushDepth`), so every system picks the upgraded value up through its
//! ordinary load path and setters. Property values the record does not
//! hold come from the prefab element and then from the original's
//! defaults of the vanilla target properties (§8); a property found in
//! none of these is reported as missing (the original knows every
//! serializable property; Abyssal knows the ones data names).

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::upgrades::{
    ModifierResult, PropValue, SubClass, UpgradeCategory, UpgradeModule, UpgradePrefabs,
    apply_modifier, is_root_name,
};
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_xml::{Element, values};

use crate::sim::signals::text::float_text;

/// The tier and class of the submarine being loaded (§1, §4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubContext {
    /// Tier 1…3 (`tier`, else from the price).
    pub tier: i32,
    /// Class (player subs only).
    pub class: SubClass,
}

impl Default for SubContext {
    fn default() -> Self {
        Self {
            tier: 1,
            class: SubClass::Undefined,
        }
    }
}

impl SubContext {
    /// Reads `tier` (default from `price`: > 20 000 → 3, > 10 000 → 2,
    /// else 1) and `class` (only when `type` is `Player`) from a
    /// submarine root element (`campaign-setup.md`).
    pub fn from_root(root: &Element) -> Self {
        let price = root
            .attr("price")
            .and_then(|v| values::parse_i32(v).ok())
            .unwrap_or(1000);
        let tier = root
            .attr("tier")
            .and_then(|v| values::parse_i32(v).ok())
            .unwrap_or(if price > 20_000 {
                3
            } else if price > 10_000 {
                2
            } else {
                1
            });
        let player = root
            .attr("type")
            .is_none_or(|t| t.trim().eq_ignore_ascii_case("player"));
        let class = if player {
            root.attr("class")
                .and_then(SubClass::parse)
                .unwrap_or_default()
        } else {
            SubClass::Undefined
        };
        Self { tier, class }
    }
}

/// What a target of an upgrade is (§6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetKey {
    /// The entity itself (saved as `<This>`).
    Root,
    /// Component `k` of the item prefab's component list.
    Component(usize),
}

/// One property reference of a target: its name as the module writes it,
/// the modifier, and the original (pre-upgrade) value once known.
#[derive(Debug, Clone, PartialEq)]
pub struct PropRef {
    /// Property name as written in the module.
    pub name: String,
    /// Modifier text.
    pub modifier: String,
    /// The original value (saved, or the value at first application).
    pub original: Option<PropValue>,
}

/// One target of an upgrade.
#[derive(Debug, Clone, PartialEq)]
pub struct TargetState {
    /// Which target.
    pub key: TargetKey,
    /// Saved element name: `This`, or the component's element name.
    pub element: String,
    /// Property references in module order.
    pub refs: Vec<PropRef>,
}

/// One upgrade on an entity (§1 "upgrade instance").
#[derive(Debug, Clone, PartialEq)]
pub struct Upgrade {
    /// Index into [`UpgradePrefabs::modules`].
    pub module: usize,
    /// Module identifier as the module spells it.
    pub identifier: String,
    /// Level (not clamped; may be 0 or negative, §7.4).
    pub level: i32,
    /// Targets in module order.
    pub targets: Vec<TargetState>,
    /// Attributes of the stored element other than `identifier`/`level`
    /// (kept and written back, §9).
    pub extra_attributes: Vec<(String, String)>,
    /// Children of the stored element that name no target (kept, §9).
    pub extra_children: Vec<Element>,
}

/// A stored upgrade of an entity, in document order.
#[derive(Debug, Clone, PartialEq)]
pub enum UpgradeEntry {
    /// A module that exists and was admitted.
    Known(Upgrade),
    /// An `<Upgrade>` naming no module: kept verbatim (§9 save policy).
    Unknown(Element),
}

impl UpgradeEntry {
    /// The element to write back (§7.1, §9).
    pub fn to_element(&self) -> Element {
        match self {
            Self::Known(u) => u.to_element(),
            Self::Unknown(e) => e.clone(),
        }
    }
}

/// A property's value type (§5.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PropKind {
    Float,
    Int,
    Bool,
    Other,
}

/// Setter clamps of the vanilla target properties (§8).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Clamp {
    None,
    Min(f32),
    Range(f32, f32),
    /// NaN and ±∞ are ignored, else at least the bound.
    FiniteMin(f32),
}

/// A known property: owner (`""` = item root, `structure`, or a component
/// class name), name, type, default, setter clamp. Matches original
/// behaviour: the defaults and setters of `upgrades.md` §8.
const KNOWN: &[(&str, &str, PropKind, f32, Clamp)] = &[
    (
        "",
        "healthmultiplier",
        PropKind::Float,
        1.0,
        Clamp::Min(0.0),
    ),
    (
        "",
        "offsetonselectedmultiplier",
        PropKind::Float,
        1.0,
        Clamp::None,
    ),
    (
        "structure",
        "maxhealth",
        PropKind::Float,
        100.0,
        Clamp::None,
    ),
    (
        "structure",
        "crushdepth",
        PropKind::Float,
        3500.0,
        Clamp::Min(3500.0),
    ),
    (
        "fabricator",
        "fabricationspeed",
        PropKind::Float,
        1.0,
        Clamp::None,
    ),
    (
        "deconstructor",
        "deconstructionspeed",
        PropKind::Float,
        1.0,
        Clamp::None,
    ),
    ("*", "powerconsumption", PropKind::Float, 0.0, Clamp::None),
    (
        "turret",
        "rotationspeedlowskill",
        PropKind::Float,
        1.0,
        Clamp::None,
    ),
    (
        "lightcomponent",
        "range",
        PropKind::Float,
        100.0,
        Clamp::Range(0.0, 4096.0),
    ),
    (
        "singularityreactor",
        "maxpoweroutput",
        PropKind::Float,
        10_000.0,
        Clamp::Min(0.0),
    ),
    (
        "singularityreactor",
        "fuelconsumptionrate",
        PropKind::Float,
        0.2,
        Clamp::FiniteMin(0.0),
    ),
    (
        "reactor",
        "maxpoweroutput",
        PropKind::Float,
        10_000.0,
        Clamp::Min(0.0),
    ),
    (
        "reactor",
        "meltdowndelay",
        PropKind::Float,
        120.0,
        Clamp::Min(0.0),
    ),
    (
        "reactor",
        "fuelconsumptionrate",
        PropKind::Float,
        0.2,
        Clamp::FiniteMin(0.0),
    ),
    ("pump", "maxflow", PropKind::Float, 80.0, Clamp::None),
    (
        "engine",
        "maxforce",
        PropKind::Float,
        500.0,
        Clamp::Min(0.0),
    ),
    (
        "powercontainer",
        "capacity",
        PropKind::Float,
        10.0,
        Clamp::Min(1.0),
    ),
    (
        "powercontainer",
        "maxrechargespeed",
        PropKind::Float,
        10.0,
        Clamp::Min(1.0),
    ),
    (
        "powertransfer",
        "fireprobability",
        PropKind::Float,
        0.15,
        Clamp::None,
    ),
    (
        "powertransfer",
        "overloadvoltage",
        PropKind::Float,
        2.0,
        Clamp::None,
    ),
    (
        "powerdistributor",
        "fireprobability",
        PropKind::Float,
        0.15,
        Clamp::None,
    ),
    (
        "powerdistributor",
        "overloadvoltage",
        PropKind::Float,
        2.0,
        Clamp::None,
    ),
    (
        "repairable",
        "fixdurationlowskill",
        PropKind::Float,
        100.0,
        Clamp::None,
    ),
    (
        "repairable",
        "skillrequirementmultiplier",
        PropKind::Float,
        1.0,
        Clamp::None,
    ),
    (
        "sonar",
        "hasmineralscanner",
        PropKind::Bool,
        0.0,
        Clamp::None,
    ),
];

fn known(owner: &str, name: &str) -> Option<(PropKind, f32, Clamp)> {
    KNOWN
        .iter()
        .find(|(o, n, ..)| {
            (o.eq_ignore_ascii_case(owner) || *o == "*" && !owner.is_empty())
                && n.eq_ignore_ascii_case(name)
        })
        .map(|&(_, _, k, d, c)| (k, d, c))
}

/// Parses a saved value text: float, else bool, else the text (§7.3).
fn saved_value(text: &str) -> PropValue {
    if let Ok(f) = values::parse_f32(text.trim()) {
        PropValue::Number(f)
    } else if let Ok(b) = values::parse_bool(text.trim()) {
        PropValue::Bool(b)
    } else {
        PropValue::Text(text.to_owned())
    }
}

/// Writes a value as property text (floats as float text).
fn value_text(v: &PropValue, kind: PropKind) -> String {
    match v {
        PropValue::Number(f) if kind == PropKind::Int => format!("{}", f.round_ties_even() as i64),
        PropValue::Number(f) => float_text(*f),
        PropValue::Bool(true) => "True".to_owned(),
        PropValue::Bool(false) => "False".to_owned(),
        PropValue::Text(t) => t.clone(),
    }
}

/// Writes a saved original (§9): floats as float text except infinities
/// (`INF` / `-INF`), bools lower case, text as is.
fn original_text(v: &PropValue) -> String {
    match v {
        PropValue::Number(f) if f.is_infinite() => if *f > 0.0 { "INF" } else { "-INF" }.to_owned(),
        PropValue::Number(f) => float_text(*f),
        PropValue::Bool(b) => b.to_string(),
        PropValue::Text(t) => t.clone(),
    }
}

impl Upgrade {
    /// The `<Upgrade>` element (§7.1, §9): one child per target in target
    /// order, one grandchild per reference with an original value.
    pub fn to_element(&self) -> Element {
        let mut el = Element {
            name: "Upgrade".to_owned(),
            attributes: vec![
                ("identifier".to_owned(), self.identifier.clone()),
                ("level".to_owned(), self.level.to_string()),
            ],
            ..Element::default()
        };
        el.attributes.extend(self.extra_attributes.iter().cloned());
        for t in &self.targets {
            let mut child = Element {
                name: t.element.clone(),
                ..Element::default()
            };
            for r in &t.refs {
                match &r.original {
                    Some(v) => child.children.push(Element {
                        name: r.name.clone(),
                        attributes: vec![("value".to_owned(), original_text(v))],
                        ..Element::default()
                    }),
                    None => {
                        tracing::warn!(
                            "upgrade \"{}\": no original value for {}; not saved",
                            self.identifier,
                            r.name
                        );
                    }
                }
            }
            el.children.push(child);
        }
        el.children.extend(self.extra_children.iter().cloned());
        el
    }
}

/// Where an entity's property values live while it loads.
trait Host {
    /// The current value and its kind, `None` = no such property.
    fn get(&self, key: TargetKey, name: &str) -> Option<(PropKind, PropValue)>;
    /// Assigns through the setter (clamps of §8).
    fn set(&mut self, key: TargetKey, name: &str, kind: PropKind, value: PropValue);
    /// Components of the same class as `element` name (`This` = root).
    fn keys_named(&self, element: &str) -> Vec<TargetKey>;
}

/// Infers a kind from a text (bool, number, other).
fn infer(text: &str) -> (PropKind, PropValue) {
    if let Ok(b) = values::parse_bool(text.trim()) {
        (PropKind::Bool, PropValue::Bool(b))
    } else if let Ok(f) = values::parse_f32(text.trim()) {
        (PropKind::Float, PropValue::Number(f))
    } else {
        (PropKind::Other, PropValue::Text(text.to_owned()))
    }
}

/// Reads `text` as a value of `kind`.
fn typed(kind: PropKind, text: &str) -> Option<PropValue> {
    match kind {
        PropKind::Float | PropKind::Int => {
            values::parse_f32(text.trim()).ok().map(PropValue::Number)
        }
        PropKind::Bool => values::parse_bool(text.trim()).ok().map(PropValue::Bool),
        PropKind::Other => Some(PropValue::Text(text.to_owned())),
    }
}

fn attr_of<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// Resolves a property: the first text found, typed by the known table
/// or inferred.
fn resolve(owner: &str, name: &str, texts: &[Option<&str>]) -> Option<(PropKind, PropValue)> {
    let k = known(owner, name);
    if let Some(t) = texts.iter().flatten().next() {
        return match k {
            Some((kind, ..)) => typed(kind, t).map(|v| (kind, v)),
            None => Some(infer(t)),
        };
    }
    k.map(|(kind, default, _)| {
        (
            kind,
            if kind == PropKind::Bool {
                PropValue::Bool(default != 0.0)
            } else {
                PropValue::Number(default)
            },
        )
    })
}

/// The value the setter stores; `None` when it ignores the value.
fn clamp_for(owner: &str, name: &str, v: PropValue) -> Option<PropValue> {
    Some(match (known(owner, name).map(|k| k.2), v) {
        (Some(Clamp::Min(m)), PropValue::Number(f)) => PropValue::Number(f.max(m)),
        (Some(Clamp::Range(a, b)), PropValue::Number(f)) => PropValue::Number(f.clamp(a, b)),
        (Some(Clamp::FiniteMin(_)), PropValue::Number(f)) if !f.is_finite() => return None,
        (Some(Clamp::FiniteMin(m)), PropValue::Number(f)) => PropValue::Number(f.max(m)),
        (_, v) => v,
    })
}

/// An item while it loads: the record's component elements, which of them
/// were already read (document order), and the values upgrades wrote.
struct ItemHost<'a> {
    prefab: &'a ItemPrefab,
    el: &'a Element,
    components: &'a [Option<Element>],
    loaded: Vec<bool>,
    written: HashMap<(TargetKey, String), (PropKind, PropValue)>,
}

impl ItemHost<'_> {
    fn owner(&self, key: TargetKey) -> String {
        match key {
            TargetKey::Root => String::new(),
            TargetKey::Component(k) => self
                .prefab
                .components
                .get(k)
                .map_or(String::new(), |c| c.name.to_ascii_lowercase()),
        }
    }
}

impl Host for ItemHost<'_> {
    fn get(&self, key: TargetKey, name: &str) -> Option<(PropKind, PropValue)> {
        if let Some(v) = self.written.get(&(key, name.to_ascii_lowercase())) {
            return Some(v.clone());
        }
        match key {
            TargetKey::Root => resolve(
                "",
                name,
                &[self.el.attr(name), attr_of(&self.prefab.attributes, name)],
            ),
            TargetKey::Component(k) => {
                let def = self.prefab.components.get(k)?;
                let saved = if self.loaded.get(k).copied().unwrap_or(false) {
                    self.components.get(k).and_then(Option::as_ref)
                } else {
                    None
                };
                resolve(
                    &def.name,
                    name,
                    &[saved.and_then(|e| e.attr(name)), def.element.attr(name)],
                )
            }
        }
    }

    fn set(&mut self, key: TargetKey, name: &str, kind: PropKind, value: PropValue) {
        let owner = self.owner(key);
        if let Some(v) = clamp_for(&owner, name, value) {
            self.written
                .insert((key, name.to_ascii_lowercase()), (kind, v));
        }
    }

    fn keys_named(&self, element: &str) -> Vec<TargetKey> {
        if element.eq_ignore_ascii_case("this") {
            return vec![TargetKey::Root];
        }
        self.prefab
            .components
            .iter()
            .enumerate()
            .filter(|(_, c)| c.name.eq_ignore_ascii_case(element))
            .map(|(k, _)| TargetKey::Component(k))
            .collect()
    }
}

/// A structure while it loads.
struct StructureHost<'a> {
    el: &'a Element,
    written: HashMap<String, (PropKind, PropValue)>,
}

impl Host for StructureHost<'_> {
    fn get(&self, key: TargetKey, name: &str) -> Option<(PropKind, PropValue)> {
        if key != TargetKey::Root {
            return None;
        }
        if let Some(v) = self.written.get(&name.to_ascii_lowercase()) {
            return Some(v.clone());
        }
        resolve("structure", name, &[self.el.attr(name)])
    }

    fn set(&mut self, key: TargetKey, name: &str, kind: PropKind, value: PropValue) {
        if key == TargetKey::Root
            && let Some(v) = clamp_for("structure", name, value)
        {
            self.written.insert(name.to_ascii_lowercase(), (kind, v));
        }
    }

    fn keys_named(&self, element: &str) -> Vec<TargetKey> {
        if element.eq_ignore_ascii_case("this") {
            vec![TargetKey::Root]
        } else {
            Vec::new()
        }
    }
}

/// Builds an upgrade from a stored element (§7.3 steps 1–2): targets from
/// the module, saved originals from the element.
fn build(
    module_index: usize,
    module: &UpgradeModule,
    stored: &Element,
    item_components: Option<&ItemPrefab>,
) -> Upgrade {
    let mut targets: Vec<TargetState> = Vec::new();
    for t in &module.targets {
        let keys: Vec<(TargetKey, String)> = if t.is_root() {
            vec![(TargetKey::Root, "This".to_owned())]
        } else if let Some(prefab) = item_components {
            prefab
                .components
                .iter()
                .enumerate()
                .filter(|(_, c)| c.name.eq_ignore_ascii_case(&t.name))
                .map(|(k, c)| (TargetKey::Component(k), c.name.clone()))
                .collect()
        } else {
            Vec::new()
        };
        for (key, element) in keys {
            if targets.iter().any(|x| x.key == key) {
                continue;
            }
            let saved = stored.children.iter().find(|c| c.is(&element));
            let refs = t
                .properties
                .iter()
                .map(|(name, modifier)| PropRef {
                    name: name.clone(),
                    modifier: modifier.clone(),
                    original: saved.and_then(|s| {
                        s.children
                            .iter()
                            .filter(|g| g.is(name))
                            .filter_map(|g| g.attr("value"))
                            .map(saved_value)
                            .next_back()
                    }),
                })
                .collect();
            targets.push(TargetState { key, element, refs });
        }
    }
    let level = stored
        .attr("level")
        .and_then(|v| values::parse_i32(v).ok())
        .unwrap_or(1);
    let extra_attributes = stored
        .attributes
        .iter()
        .filter(|(n, _)| !n.eq_ignore_ascii_case("identifier") && !n.eq_ignore_ascii_case("level"))
        .cloned()
        .collect();
    let extra_children = stored
        .children
        .iter()
        // Target children of this or an earlier module version are not
        // kept: their originals are rewritten or reset (§7.3 step 3).
        .filter(|c| {
            !c.is("this")
                && !item_components.is_some_and(|p| p.components.iter().any(|d| c.is(&d.name)))
        })
        .cloned()
        .collect();
    Upgrade {
        module: module_index,
        identifier: module.identifier.clone(),
        level,
        targets,
        extra_attributes,
        extra_children,
    }
}

/// §7.3 step 3: saved properties the upgrade no longer references are
/// set back to their saved value, with a warning.
fn reset_dropped(stored: &Element, up: &Upgrade, host: &mut dyn Host, issues: &mut Vec<String>) {
    for saved in &stored.children {
        for g in &saved.children {
            let referenced = up
                .targets
                .iter()
                .any(|t| t.refs.iter().any(|r| r.name.eq_ignore_ascii_case(&g.name)));
            if referenced {
                continue;
            }
            let Some(text) = g.attr("value") else {
                continue;
            };
            issues.push(format!(
                "upgrade \"{}\" no longer affects {}.{}; resetting it to the saved value",
                up.identifier, saved.name, g.name
            ));
            for key in host.keys_named(&saved.name) {
                let Some((kind, _)) = host.get(key, &g.name) else {
                    continue;
                };
                match typed(kind, text) {
                    Some(v) => host.set(key, &g.name, kind, v),
                    None => issues.push(format!(
                        "upgrade \"{}\": cannot convert \"{text}\" for {}",
                        up.identifier, g.name
                    )),
                }
            }
        }
    }
}

/// `ApplyUpgrade` (§7.5): each reference takes the current value as its
/// original if it has none, then the modifier result is assigned.
fn apply(up: &mut Upgrade, host: &mut dyn Host, issues: &mut Vec<String>) {
    let level = up.level;
    for t in &mut up.targets {
        for r in &mut t.refs {
            let Some((kind, current)) = host.get(t.key, &r.name) else {
                issues.push(format!(
                    "upgrade \"{}\": the target {} has no property \"{}\"",
                    up.identifier, t.element, r.name
                ));
                continue;
            };
            if kind == PropKind::Other {
                issues.push(format!(
                    "upgrade \"{}\": {} is not a number or bool; left unchanged",
                    up.identifier, r.name
                ));
                continue;
            }
            let original = r.original.get_or_insert(current).clone();
            match apply_modifier(&r.modifier, &original, level) {
                ModifierResult::Number(v) => {
                    let v = if kind == PropKind::Bool {
                        PropValue::Bool(v != 0.0)
                    } else if kind == PropKind::Int {
                        PropValue::Number(v.round_ties_even())
                    } else {
                        PropValue::Number(v)
                    };
                    host.set(t.key, &r.name, kind, v);
                }
                ModifierResult::Bool(b) => {
                    let v = if kind == PropKind::Bool {
                        PropValue::Bool(b)
                    } else {
                        PropValue::Number(if b { 1.0 } else { 0.0 })
                    };
                    host.set(t.key, &r.name, kind, v);
                }
                ModifierResult::Unchanged(why) => {
                    issues.push(format!("upgrade \"{}\": {why}", up.identifier));
                }
            }
        }
    }
}

/// Adds an upgrade (§7.4 after admission): an existing one with the same
/// module gets the level added and is re-applied; otherwise the new one
/// is applied and appended.
fn add(
    entries: &mut Vec<UpgradeEntry>,
    mut up: Upgrade,
    host: &mut dyn Host,
    issues: &mut Vec<String>,
) {
    if let Some(UpgradeEntry::Known(existing)) = entries
        .iter_mut()
        .find(|e| matches!(e, UpgradeEntry::Known(u) if u.module == up.module))
    {
        existing.level += up.level;
        apply(existing, host, issues);
    } else {
        apply(&mut up, host, issues);
        entries.push(UpgradeEntry::Known(up));
    }
}

/// Whether a category takes an item for some module (§3.2 without one).
pub fn category_accepts(category: &UpgradeCategory, prefab: &ItemPrefab) -> bool {
    let allowed: Vec<String> = attr_of(&prefab.attributes, "allowedupgrades")
        .map(|v| values::identifier_list(v).map(str::to_owned).collect())
        .unwrap_or_default();
    !category.wall && category.accepts_prefab(&prefab.identifier, &prefab.tags, &allowed)
}

/// Whether an upgrade can go on an item (§3.2, §7.4). `disallowed` is the
/// item's own list, `None`: its prefab's.
pub fn item_admits(
    upgrades: &UpgradePrefabs,
    module: &UpgradeModule,
    prefab: &ItemPrefab,
    disallowed: Option<&[String]>,
    sub: Option<SubContext>,
) -> bool {
    let own: Vec<String>;
    let list = match disallowed {
        Some(d) => d,
        None => {
            own = attr_of(&prefab.attributes, "disallowedupgrades")
                .map(|v| values::identifier_list(v).map(str::to_owned).collect())
                .unwrap_or_default();
            &own
        }
    };
    admits(upgrades, module, prefab, list, sub)
}

/// `CanBeApplied` (§3.2) of any of the module's categories, plus the
/// item's own `DisallowedUpgrades` (§7.4).
fn admits(
    upgrades: &UpgradePrefabs,
    module: &UpgradeModule,
    prefab: &ItemPrefab,
    disallowed: &[String],
    sub: Option<SubContext>,
) -> bool {
    if disallowed
        .iter()
        .any(|d| d.eq_ignore_ascii_case(&module.identifier))
    {
        return false;
    }
    if let Some(s) = sub
        && module.max_level_for(s.tier, s.class, 0, 0) <= 0
    {
        return false;
    }
    let allowed: Vec<String> = attr_of(&prefab.attributes, "allowedupgrades")
        .map(|v| values::identifier_list(v).map(str::to_owned).collect())
        .unwrap_or_default();
    upgrades.resolved_categories(module).any(|c| {
        if c.wall {
            return false;
        }
        let blocked = disallowed.iter().any(|d| {
            module
                .categories
                .iter()
                .any(|mc| mc.eq_ignore_ascii_case(d))
        });
        !blocked && c.accepts_prefab(&prefab.identifier, &prefab.tags, &allowed)
    })
}

/// What loading an item's stored upgrades changed.
#[derive(Debug, Default)]
pub struct ItemUpgrades {
    /// The stored upgrades kept on the item, in document order.
    pub entries: Vec<UpgradeEntry>,
    /// Item-level properties the upgrades set (lower-case name, text).
    pub root: Vec<(String, String)>,
}

/// Loads an item's stored upgrades (§7.2–§7.6, §12 step 3) and writes the
/// upgraded component properties into `components` (the record's
/// component elements, aligned with the prefab's components).
/// `sub` is `None` for an item outside any submarine (applicability is
/// then not checked, §14).
pub fn load_item(
    prefabs: &MapPrefabs,
    prefab: &ItemPrefab,
    el: &Element,
    components: &mut [Option<Element>],
    sub: Option<SubContext>,
    issues: &mut Vec<String>,
) -> ItemUpgrades {
    let upgrades = &prefabs.upgrades;
    if !el.children.iter().any(|c| c.is("upgrade")) {
        return ItemUpgrades::default();
    }
    let disallowed: Vec<String> = el
        .attr("disallowedupgrades")
        .or_else(|| attr_of(&prefab.attributes, "disallowedupgrades"))
        .map(|v| values::identifier_list(v).map(str::to_owned).collect())
        .unwrap_or_default();
    let mut host = ItemHost {
        prefab,
        el,
        components,
        loaded: vec![false; prefab.components.len()],
        written: HashMap::default(),
    };
    let mut entries = Vec::new();
    // The component matching of the item loader (`submarine-format.md`
    // §3.3.2): first not-yet-loaded component with exactly that name.
    let mut taken = vec![false; prefab.components.len()];
    for child in &el.children {
        if child.is("itemstats") || child.is("previousswapstate") {
            continue;
        }
        if !child.is("upgrade") {
            if let Some(k) = prefab
                .components
                .iter()
                .enumerate()
                .position(|(i, c)| c.name == child.name && !taken[i])
            {
                taken[k] = true;
                host.loaded[k] = true;
                // The component's load overwrites what an earlier upgrade
                // wrote into the properties it saves.
                host.written.retain(|(key, name), _| {
                    *key != TargetKey::Component(k) || child.attr(name).is_none()
                });
            }
            continue;
        }
        let id = child.attr("identifier").unwrap_or("").trim();
        let Some(mi) = upgrades.module_index(id) else {
            issues.push(format!("unknown upgrade module \"{id}\"; kept as is"));
            entries.push(UpgradeEntry::Unknown(child.clone()));
            continue;
        };
        let module = &upgrades.modules[mi];
        if !admits(upgrades, module, prefab, &disallowed, sub) {
            issues.push(format!(
                "upgrade \"{}\" cannot be applied to \"{}\"; dropped",
                module.identifier, prefab.identifier
            ));
            continue;
        }
        let up = build(mi, module, child, Some(prefab));
        reset_dropped(child, &up, &mut host, issues);
        add(&mut entries, up, &mut host, issues);
    }
    // §7.6 step 3: every upgrade applied again, in list order.
    for e in &mut entries {
        if let UpgradeEntry::Known(u) = e {
            apply(u, &mut host, issues);
        }
    }
    let mut root = Vec::new();
    let mut written: Vec<_> = host.written.into_iter().collect();
    written.sort_by(|a, b| format!("{:?}{}", a.0.0, a.0.1).cmp(&format!("{:?}{}", b.0.0, b.0.1)));
    for ((key, name), (kind, value)) in written {
        let text = value_text(&value, kind);
        match key {
            TargetKey::Root => root.push((name, text)),
            TargetKey::Component(k) => {
                let Some(slot) = components.get_mut(k) else {
                    continue;
                };
                let el = slot.get_or_insert_with(|| Element {
                    name: prefab.components[k].name.clone(),
                    ..Element::default()
                });
                set_attr(el, &name, text);
            }
        }
    }
    ItemUpgrades { entries, root }
}

/// Sets an attribute (case-insensitive name), appending it when absent.
fn set_attr(el: &mut Element, name: &str, value: String) {
    match el
        .attributes
        .iter_mut()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
    {
        Some(slot) => slot.1 = value,
        None => el.attributes.push((name.to_owned(), value)),
    }
}

/// What loading a structure's stored upgrades changed.
#[derive(Debug, Default)]
pub struct StructureUpgrades {
    /// The stored upgrades kept, in document order.
    pub entries: Vec<UpgradeEntry>,
    /// Upgraded `MaxHealth`.
    pub max_health: Option<f32>,
    /// Upgraded `CrushDepth`.
    pub crush_depth: Option<f32>,
}

/// Loads a structure's stored upgrades (§7.2, §7.4, §7.7, §12 step 2):
/// wall modules only, no tier check, applied once each in document order.
pub fn load_structure(
    prefabs: &MapPrefabs,
    el: &Element,
    issues: &mut Vec<String>,
) -> StructureUpgrades {
    let upgrades = &prefabs.upgrades;
    if !el.children.iter().any(|c| c.is("upgrade")) {
        return StructureUpgrades::default();
    }
    let mut host = StructureHost {
        el,
        written: HashMap::default(),
    };
    let mut entries = Vec::new();
    for child in el.children.iter().filter(|c| c.is("upgrade")) {
        let id = child.attr("identifier").unwrap_or("").trim();
        let Some(mi) = upgrades.module_index(id) else {
            issues.push(format!(
                "error loading upgrade \"{id}\": no such module; kept as is"
            ));
            entries.push(UpgradeEntry::Unknown(child.clone()));
            continue;
        };
        let module = &upgrades.modules[mi];
        if !upgrades.is_wall_module(module) {
            issues.push(format!(
                "upgrade \"{}\" is not a wall upgrade; dropped",
                module.identifier
            ));
            continue;
        }
        let up = build(mi, module, child, None);
        reset_dropped(child, &up, &mut host, issues);
        add(&mut entries, up, &mut host, issues);
    }
    let number = |name: &str| match host.written.get(name) {
        Some((_, PropValue::Number(v))) => Some(*v),
        _ => None,
    };
    StructureUpgrades {
        max_health: number("maxhealth"),
        crush_depth: number("crushdepth"),
        entries,
    }
}

/// The decorative sprites an item gets from its upgrades (§10, client):
/// per upgrade (each was added as a new entry), the item prefab's
/// `<UpgradeOverride>` list for that module when it has one, else the
/// module's own `<DecorativeSprite>` list.
pub fn decorative_sprites<'a>(
    prefabs: &'a MapPrefabs,
    prefab: &'a ItemPrefab,
    entries: &[UpgradeEntry],
) -> Vec<&'a abyssal_content::prefabs::DecorativeSprite> {
    let mut out = Vec::new();
    for e in entries {
        let UpgradeEntry::Known(u) = e else { continue };
        let Some(m) = prefabs.upgrades.modules.get(u.module) else {
            continue;
        };
        match prefab
            .upgrade_overrides
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(&m.identifier))
        {
            Some((_, list)) => out.extend(list.iter()),
            None => out.extend(m.decorative_sprites.iter()),
        }
    }
    out
}

/// The real-world crush depth of a submarine's walls (`upgrades.md` §8
/// `CrushDepth`): the minimum over walls with a body that are not
/// indestructible; `None` without such walls.
pub fn crush_depth(sub: &crate::Submarine, prefabs: &MapPrefabs) -> Option<f32> {
    sub.entities
        .iter()
        .filter_map(|e| match &e.kind {
            crate::EntityKind::Structure(s) => Some(s),
            _ => None,
        })
        .filter(|s| !s.indestructible && prefabs.structures.get(s.prefab).is_some_and(|p| p.body))
        .map(|s| s.crush_depth)
        .min_by(f32::total_cmp)
}

/// True when an element name targets the entity itself.
pub fn is_root_target(name: &str) -> bool {
    is_root_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sub_context_from_root() {
        let root = abyssal_xml::Document::parse(
            r#"<Submarine price="12000" class="DeepDiver" type="Player"/>"#,
        )
        .expect("xml")
        .root;
        assert_eq!(
            SubContext::from_root(&root),
            SubContext {
                tier: 2,
                class: SubClass::Scout
            }
        );
        let outpost =
            abyssal_xml::Document::parse(r#"<Submarine tier="3" class="Attack" type="Outpost"/>"#)
                .expect("xml")
                .root;
        assert_eq!(
            SubContext::from_root(&outpost),
            SubContext {
                tier: 3,
                class: SubClass::Undefined
            }
        );
    }

    #[test]
    fn setter_clamps() {
        let n = |v: f32| clamp_for("reactor", "FuelConsumptionRate", PropValue::Number(v));
        // §8: NaN and ±∞ ignored, otherwise max(0, v).
        assert_eq!(n(-5.0), Some(PropValue::Number(0.0)));
        assert_eq!(n(0.3), Some(PropValue::Number(0.3)));
        assert_eq!(n(f32::NAN), None);
        assert_eq!(n(f32::INFINITY), None);
        assert_eq!(n(f32::NEG_INFINITY), None);
        let c = clamp_for("structure", "crushdepth", PropValue::Number(100.0));
        assert_eq!(c, Some(PropValue::Number(3500.0)));
        let r = clamp_for("LightComponent", "range", PropValue::Number(9000.0));
        assert_eq!(r, Some(PropValue::Number(4096.0)));
    }

    #[test]
    fn original_texts() {
        assert_eq!(original_text(&PropValue::Number(f32::INFINITY)), "INF");
        assert_eq!(original_text(&PropValue::Number(0.15)), "0.15");
        assert_eq!(original_text(&PropValue::Bool(true)), "true");
        assert_eq!(value_text(&PropValue::Number(4.5), PropKind::Int), "4");
        assert_eq!(value_text(&PropValue::Number(5.5), PropKind::Int), "6");
        assert_eq!(saved_value("INF"), PropValue::Text("INF".into()));
    }
}
