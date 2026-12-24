// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Submarine upgrade categories and modules (content type
//! `UpgradeModules`), the maximum level per submarine, percentages and
//! the modifier maths.
//!
//! Rules: `docs/specs/upgrades.md` §2–§5 (content, categories, modules,
//! max level, modifiers), §10 (decorative sprites), §13.1–§13.2 (prices
//! and resource costs, phase-5 data).

use abyssal_core::collections::HashMap;

use abyssal_xml::{Element, values};

use super::attrs::{bool_or, f32_or, i32_or, str_or};
use super::decorative::{DecorativeSprite, parse_decorative};
use super::sprite::{Resolve, SpriteDef, TextureContext, parse_sprite};

/// One upgrade module file of an enabled package.
pub struct UpgradeFile<'a> {
    /// Root element.
    pub root: &'a Element,
    /// Package index: core 0, then regular packages from the top.
    pub priority: usize,
    /// Resolver of the owning package.
    pub resolve: &'a Resolve<'a>,
}

/// A submarine class as upgrade max levels read it (`campaign-setup.md`;
/// `DeepDiver` is a scout).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubClass {
    /// No class.
    #[default]
    Undefined,
    /// Scout (also `DeepDiver`).
    Scout,
    /// Attack.
    Attack,
    /// Transport.
    Transport,
}

impl SubClass {
    /// Parses an enum value: a name (case-insensitive) or its number
    /// (`xml-reading.md` §4 enum rules). Unknown → `None`.
    pub fn parse(value: &str) -> Option<Self> {
        let v = value.trim();
        Some(match v.to_ascii_lowercase().as_str() {
            "undefined" | "0" => Self::Undefined,
            "scout" | "deepdiver" | "1" => Self::Scout,
            "attack" | "2" => Self::Attack,
            "transport" | "3" => Self::Transport,
            _ => return None,
        })
    }
}

/// A category (§3.1).
#[derive(Debug, Clone, PartialEq)]
pub struct UpgradeCategory {
    /// Identifier as written.
    pub identifier: String,
    /// Item prefab tags or identifiers it accepts (lower-cased).
    pub items: Vec<String>,
    /// Targets structures (walls) only.
    pub wall: bool,
    /// `name`.
    pub name: String,
    /// `nameidentifier`.
    pub name_identifier: String,
    /// Shown in the store's customize tab (phase 5).
    pub show_in_customize_tab: bool,
}

impl UpgradeCategory {
    /// Parses a `<UpgradeCategory>` element.
    pub fn parse(el: &Element) -> Self {
        let identifier = str_or(el, "identifier").trim().to_owned();
        let lower = identifier.to_ascii_lowercase();
        Self {
            items: values::identifier_list(str_or(el, "items"))
                .map(str::to_ascii_lowercase)
                .collect(),
            wall: bool_or(el, "wallupgrade", false),
            name: str_or(el, "name").to_owned(),
            name_identifier: str_or(el, "nameidentifier").trim().to_owned(),
            show_in_customize_tab: bool_or(
                el,
                "showincustomizetab",
                lower == "weapons" || lower == "swappablemechanicaldevices",
            ),
            identifier,
        }
    }

    /// The display name's text key (§3.1).
    pub fn name_key(&self) -> String {
        if !self.name_identifier.is_empty() {
            self.name_identifier.clone()
        } else {
            format!("UpgradeCategory.{}", self.identifier)
        }
    }

    /// Step 4 of §3.2: the item prefab lists this category in
    /// `allowedupgrades`, or `items` names the prefab's identifier or one
    /// of its tags.
    pub fn accepts_prefab(&self, identifier: &str, tags: &[String], allowed: &[String]) -> bool {
        allowed
            .iter()
            .any(|a| a.eq_ignore_ascii_case(&self.identifier))
            || self.items.iter().any(|i| {
                i.eq_ignore_ascii_case(identifier) || tags.iter().any(|t| t.eq_ignore_ascii_case(i))
            })
    }
}

/// What a `<MaxLevel>` modifier does (§4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaxLevelOp {
    /// `level` without a sign.
    Set(i32),
    /// `level` starting with `+` or `-`.
    Increase(i32),
    /// Unparsable level: no effect.
    Invalid,
}

/// One `<MaxLevel>` element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaxLevelMod {
    /// The class it applies to; `None` = a tier modifier.
    pub class: Option<SubClass>,
    /// The tier it applies to (0 never matches).
    pub tier: i32,
    /// What it does.
    pub op: MaxLevelOp,
}

/// `<Price>` (§13.1, phase 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpgradePrice {
    /// `baseprice` (−1 without warning suppression → 1000).
    pub base_price: i32,
    /// `increaselow` percentage.
    pub increase_low: i32,
    /// `increasehigh` percentage.
    pub increase_high: i32,
}

/// `<ResourceCost>` (§13.2, phase 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceCost {
    /// Item identifiers or tags.
    pub items: Vec<String>,
    /// How many.
    pub amount: i32,
    /// Inclusive level range.
    pub levels: (i32, i32),
}

impl ResourceCost {
    /// Reads the element.
    pub(crate) fn read(el: &Element) -> Self {
        Self {
            items: values::identifier_list(str_or(el, "item"))
                .map(str::to_owned)
                .collect(),
            amount: i32_or(el, "amount", 0),
            levels: parse_range(el.attr("levels")),
        }
    }
}

/// A target element of a module (§6.1): its name and the property
/// references in attribute order.
#[derive(Debug, Clone, PartialEq)]
pub struct UpgradeTarget {
    /// Element name as written.
    pub name: String,
    /// (property name as written, modifier text).
    pub properties: Vec<(String, String)>,
}

impl UpgradeTarget {
    /// The element names that target the entity itself.
    pub fn is_root(&self) -> bool {
        is_root_name(&self.name)
    }
}

/// True for `item`, `structure`, `base`, `root` and `this` (§6.1).
pub fn is_root_name(name: &str) -> bool {
    ["item", "structure", "base", "root", "this"]
        .iter()
        .any(|n| name.eq_ignore_ascii_case(n))
}

/// An upgrade module (§4).
#[derive(Debug, Clone, PartialEq)]
pub struct UpgradeModule {
    /// Identifier as written.
    pub identifier: String,
    /// Category identifiers as written.
    pub categories: Vec<String>,
    /// Base maximum level.
    pub max_level: i32,
    /// `name`.
    pub name: String,
    /// `description`.
    pub description: String,
    /// `nameidentifier`.
    pub name_identifier: String,
    /// `descriptionidentifier`.
    pub description_identifier: String,
    /// Store tooltip number.
    pub increase_on_tooltip: f32,
    /// Silences the load warnings (§4.2, §13.1).
    pub suppress_warnings: bool,
    /// Hidden in the store.
    pub hide_in_menus: bool,
    /// The last `<Price>`.
    pub price: Option<UpgradePrice>,
    /// `<MaxLevel>` modifiers in document order.
    pub max_level_mods: Vec<MaxLevelMod>,
    /// `<ResourceCost>` entries.
    pub resource_costs: Vec<ResourceCost>,
    /// Store icon.
    pub sprite: Option<SpriteDef>,
    /// Sprites drawn on upgraded items (§10).
    pub decorative_sprites: Vec<DecorativeSprite>,
    /// Target elements in document order, duplicates merged (§6.1).
    pub targets: Vec<UpgradeTarget>,
    /// From an `<Override>`.
    pub is_override: bool,
}

/// `ParsePercentage` (§5.2): an integer percentage; 1 when nothing
/// parses (also for empty text).
pub fn parse_percentage(text: &str) -> i32 {
    if text.trim().is_empty() {
        return 1;
    }
    if let Some(v) = parse_int_number(text) {
        return v;
    }
    let mut t = text;
    if t.len() > 1
        && let Some(rest) = t.strip_prefix('+')
    {
        t = rest;
    }
    if t.len() > 1
        && let Some(rest) = t.strip_suffix('%')
    {
        t = rest;
    }
    parse_int_integer(t).unwrap_or(1)
}

/// An integer with the .NET "Number" style: white space, a leading or
/// trailing sign, group separators and a decimal point followed only by
/// zeros.
fn parse_int_number(text: &str) -> Option<i32> {
    let mut t: String = text.trim().chars().filter(|c| *c != ',').collect();
    let mut negative = false;
    if let Some(rest) = t.strip_suffix('-') {
        negative = true;
        t = rest.to_owned();
    } else if let Some(rest) = t.strip_suffix('+') {
        t = rest.to_owned();
    }
    if !negative {
        if let Some(rest) = t.strip_prefix('-') {
            negative = true;
            t = rest.to_owned();
        } else if let Some(rest) = t.strip_prefix('+') {
            t = rest.to_owned();
        }
    }
    let (int, frac) = t.split_once('.').unwrap_or((&t, ""));
    if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if !frac.bytes().all(|b| b == b'0') {
        return None;
    }
    let v: i64 = int.parse().ok()?;
    i32::try_from(if negative { -v } else { v }).ok()
}

/// An integer with the .NET "Integer" style: white space and a leading
/// sign only.
fn parse_int_integer(text: &str) -> Option<i32> {
    let t = text.trim();
    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse().ok()
}

/// A float with the .NET "Number" style (no exponent): white space, a
/// leading sign, a decimal point and group separators.
fn parse_float_number(text: &str) -> Option<f32> {
    let t: String = text.trim().chars().filter(|c| *c != ',').collect();
    let body = t.strip_prefix(['+', '-']).unwrap_or(&t);
    if body.is_empty()
        || body == "."
        || !body.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || body.bytes().filter(|b| *b == b'.').count() > 1
    {
        return None;
    }
    t.parse().ok()
}

/// Parses a `<MaxLevel>` element; `Err` for a missing or empty `level`
/// (the original throws while loading the module, §4.3).
fn parse_max_level(el: &Element) -> Result<MaxLevelMod, String> {
    let class = el
        .attr("class")
        .and_then(SubClass::parse)
        .filter(|c| *c != SubClass::Undefined);
    let tier = i32_or(el, "tier", 0);
    let text = el.attr("level").unwrap_or("");
    if text.is_empty() {
        return Err("<MaxLevel> without a level".to_owned());
    }
    let op = match values::parse_f32(text.trim())
        .ok()
        .filter(|v| v.fract() == 0.0 && v.is_finite())
    {
        Some(v) => {
            let n = v as i32;
            if text.starts_with(['+', '-']) {
                MaxLevelOp::Increase(n)
            } else {
                MaxLevelOp::Set(n)
            }
        }
        None => MaxLevelOp::Invalid,
    };
    Ok(MaxLevelMod { class, tier, op })
}

/// Parses `levels="a-b"` (default 0–99).
fn parse_range(text: Option<&str>) -> (i32, i32) {
    let Some(t) = text else { return (0, 99) };
    let mut parts = t.splitn(2, '-').map(|p| p.trim().parse::<i32>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(a), Some(b)) => (a, b),
        (Some(a), None) => (a, a),
        _ => (0, 99),
    }
}

impl UpgradeModule {
    /// Parses an `<UpgradeModule>` element. Errors refuse the package;
    /// warnings are reported only.
    pub fn parse(
        el: &Element,
        ctx: TextureContext<'_>,
        is_override: bool,
        errors: &mut Vec<String>,
        warnings: &mut Vec<String>,
    ) -> Self {
        let identifier = str_or(el, "identifier").trim().to_owned();
        let suppress_warnings = bool_or(el, "suppresswarnings", false);
        let mut m = Self {
            categories: values::identifier_list(str_or(el, "categories"))
                .map(str::to_owned)
                .collect(),
            max_level: i32_or(el, "maxlevel", 1),
            name: str_or(el, "name").to_owned(),
            description: str_or(el, "description").to_owned(),
            name_identifier: str_or(el, "nameidentifier").trim().to_owned(),
            description_identifier: str_or(el, "descriptionidentifier").trim().to_owned(),
            increase_on_tooltip: f32_or(el, "increaseontooltip", 0.0),
            suppress_warnings,
            hide_in_menus: bool_or(el, "hideinmenus", false),
            price: None,
            max_level_mods: Vec::new(),
            resource_costs: Vec::new(),
            sprite: None,
            decorative_sprites: Vec::new(),
            targets: Vec::new(),
            is_override,
            identifier,
        };
        for child in &el.children {
            match child.name.to_ascii_lowercase().as_str() {
                "price" => {
                    let mut base = i32_or(child, "baseprice", -1);
                    if base == -1 && !suppress_warnings {
                        warnings.push(format!(
                            "upgrade module \"{}\" has no base price; using 1000",
                            m.identifier
                        ));
                        base = 1000;
                    }
                    m.price = Some(UpgradePrice {
                        base_price: base,
                        increase_low: parse_percentage(str_or(child, "increaselow")),
                        increase_high: parse_percentage(str_or(child, "increasehigh")),
                    });
                }
                "maxlevel" => match parse_max_level(child) {
                    Ok(mod_) => m.max_level_mods.push(mod_),
                    Err(e) => errors.push(format!("upgrade module \"{}\": {e}", m.identifier)),
                },
                "resourcecost" => m.resource_costs.push(ResourceCost::read(child)),
                "sprite" => m.sprite = parse_sprite(child, ctx, false).ok(),
                "decorativesprite" => m.decorative_sprites.push(parse_decorative(child, ctx)),
                _ => {
                    let properties: Vec<(String, String)> = child.attributes.clone();
                    for (prop, modifier) in &properties {
                        if modifier.is_empty() {
                            warnings.push(format!(
                                "upgrade module \"{}\": empty modifier for {}.{prop}; left unchanged",
                                m.identifier, child.name
                            ));
                        }
                    }
                    let same = |t: &UpgradeTarget| {
                        if t.is_root() && is_root_name(&child.name) {
                            true
                        } else {
                            t.name.eq_ignore_ascii_case(&child.name)
                        }
                    };
                    if let Some(t) = m.targets.iter_mut().find(|t| same(t)) {
                        // §6.1: the original throws (duplicate target); merge,
                        // the later attribute winning.
                        warnings.push(format!(
                            "upgrade module \"{}\": target <{}> appears twice; merged",
                            m.identifier, child.name
                        ));
                        for (k, v) in properties {
                            match t
                                .properties
                                .iter_mut()
                                .find(|(n, _)| n.eq_ignore_ascii_case(&k))
                            {
                                Some(slot) => slot.1 = v,
                                None => t.properties.push((k, v)),
                            }
                        }
                    } else {
                        m.targets.push(UpgradeTarget {
                            name: child.name.clone(),
                            properties,
                        });
                    }
                }
            }
        }
        m
    }

    /// Display name text key (§4.1).
    pub fn name_key(&self) -> String {
        if !self.name_identifier.is_empty() {
            format!("UpgradeName.{}", self.name_identifier)
        } else {
            format!("UpgradeName.{}", self.identifier)
        }
    }

    /// Description text key (§4.1).
    pub fn description_key(&self) -> String {
        if !self.description_identifier.is_empty() {
            format!("UpgradeDescription.{}", self.description_identifier)
        } else {
            format!("UpgradeDescription.{}", self.identifier)
        }
    }

    /// `GetMaxLevel` (§4.3) for a submarine of `tier` and `class`;
    /// `tier_modifier` and `tier_override` are the campaign metadata
    /// values (0 without a campaign).
    pub fn max_level_for(
        &self,
        tier: i32,
        class: SubClass,
        tier_modifier: i32,
        tier_override: i32,
    ) -> i32 {
        let mut level = self.max_level;
        let tier = (tier + tier_modifier).clamp(1, 3);
        for m in &self.max_level_mods {
            let applies = match m.class {
                Some(c) => c == class,
                None => m.tier == tier.max(tier_override),
            };
            if !applies {
                continue;
            }
            match m.op {
                MaxLevelOp::Set(v) => level = v,
                MaxLevelOp::Increase(v) => level += v,
                MaxLevelOp::Invalid => {}
            }
        }
        level
    }
}

/// What an identifier names in the shared collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Module(usize),
    Category(usize),
}

/// The active upgrade categories and modules.
#[derive(Debug, Default, Clone)]
pub struct UpgradePrefabs {
    /// Modules in registry order.
    pub modules: Vec<UpgradeModule>,
    /// Categories in registry order.
    pub categories: Vec<UpgradeCategory>,
    ids: HashMap<String, Slot>,
    /// Errors that refuse the package, with the package index.
    pub errors: Vec<(usize, String)>,
    /// Warnings, with the package index.
    pub warnings: Vec<(usize, String)>,
}

/// An element before override resolution.
struct Candidate<'a> {
    element: &'a Element,
    file: usize,
    is_override: bool,
    key: String,
    category: bool,
}

fn collect<'a>(
    el: &'a Element,
    file: usize,
    is_override: bool,
    out: &mut Vec<Candidate<'a>>,
    clears: &mut bool,
    errors: &mut Vec<String>,
) {
    match el.name.to_ascii_lowercase().as_str() {
        "override" => {
            for c in &el.children {
                collect(c, file, true, out, clears, errors);
            }
        }
        "clear" => *clears = true,
        "upgrademodules" => {
            for c in &el.children {
                collect(c, file, is_override, out, clears, errors);
            }
        }
        kind @ ("upgrademodule" | "upgradecategory") => {
            let id = str_or(el, "identifier").trim();
            if id.is_empty() {
                errors.push(format!(
                    "<{}> (line {}) has no identifier",
                    el.name, el.line
                ));
                return;
            }
            out.push(Candidate {
                element: el,
                file,
                is_override,
                key: id.to_ascii_lowercase(),
                category: kind == "upgradecategory",
            });
        }
        _ => errors.push(format!(
            "invalid upgrade modules element <{}> (line {})",
            el.name, el.line
        )),
    }
}

impl UpgradePrefabs {
    /// Builds the registry (§2.1): one collection keyed by identifier for
    /// modules and categories, overrides and `<Clear>` as for other
    /// prefabs (`content-packages.md` §5.2).
    pub fn build(files: &[UpgradeFile<'_>]) -> Self {
        let mut out = Self::default();
        let mut candidates = Vec::new();
        let mut clear_floor: Option<usize> = None;
        for (i, f) in files.iter().enumerate() {
            let mut clears = false;
            let mut errors = Vec::new();
            collect(f.root, i, false, &mut candidates, &mut clears, &mut errors);
            out.errors
                .extend(errors.into_iter().map(|e| (f.priority, e)));
            if clears {
                clear_floor = Some(clear_floor.map_or(f.priority, |c| c.max(f.priority)));
            }
        }
        let mut order: Vec<String> = Vec::new();
        let mut chosen: HashMap<String, Candidate<'_>> = HashMap::default();
        for c in candidates {
            let priority = files[c.file].priority;
            if clear_floor.is_some_and(|floor| priority < floor) {
                continue;
            }
            match chosen.get(&c.key) {
                None => {
                    order.push(c.key.clone());
                    chosen.insert(c.key.clone(), c);
                }
                Some(existing) => {
                    let existing_priority = files[existing.file].priority;
                    if c.is_override {
                        if !existing.is_override || priority < existing_priority {
                            chosen.insert(c.key.clone(), c);
                        }
                    } else if !existing.is_override {
                        out.errors.push((
                            priority,
                            format!(
                                "an upgrade prefab with the identifier \"{}\" already exists; try overriding",
                                str_or(c.element, "identifier").trim()
                            ),
                        ));
                    }
                }
            }
        }
        for key in order {
            let Some(c) = chosen.remove(&key) else {
                continue;
            };
            let file = &files[c.file];
            if c.category {
                out.ids.insert(key, Slot::Category(out.categories.len()));
                out.categories.push(UpgradeCategory::parse(c.element));
                continue;
            }
            let ctx = TextureContext {
                folder: "",
                resolve: file.resolve,
            };
            let (mut errors, mut warnings) = (Vec::new(), Vec::new());
            let m = UpgradeModule::parse(c.element, ctx, c.is_override, &mut errors, &mut warnings);
            out.errors
                .extend(errors.into_iter().map(|e| (file.priority, e)));
            out.warnings
                .extend(warnings.into_iter().map(|e| (file.priority, e)));
            out.ids.insert(key, Slot::Module(out.modules.len()));
            out.modules.push(m);
        }
        out.overlap_warnings(files);
        out
    }

    /// §4.2: non-override modules that change the same property of the
    /// same target on the same item kind get a warning.
    fn overlap_warnings(&mut self, files: &[UpgradeFile<'_>]) {
        let priority = files.first().map_or(0, |f| f.priority);
        let mut found = Vec::new();
        for (i, a) in self.modules.iter().enumerate() {
            for b in &self.modules[i + 1..] {
                if a.is_override || b.is_override || a.suppress_warnings || b.suppress_warnings {
                    continue;
                }
                let items = |m: &UpgradeModule| -> Vec<String> {
                    self.resolved_categories(m)
                        .flat_map(|c| c.items.iter().cloned())
                        .collect()
                };
                let (ia, ib) = (items(a), items(b));
                if !ia.iter().any(|x| ib.contains(x)) {
                    continue;
                }
                let shared = a.targets.iter().any(|ta| {
                    b.targets.iter().any(|tb| {
                        ta.name == tb.name
                            && ta
                                .properties
                                .iter()
                                .any(|(p, _)| tb.properties.iter().any(|(q, _)| p == q))
                    })
                });
                if shared {
                    found.push(format!(
                        "upgrade modules \"{}\" and \"{}\" affect the same property",
                        a.identifier, b.identifier
                    ));
                }
            }
        }
        self.warnings
            .extend(found.into_iter().map(|w| (priority, w)));
    }

    /// Module index by identifier (case-insensitive).
    pub fn module_index(&self, identifier: &str) -> Option<usize> {
        match self.ids.get(&identifier.trim().to_ascii_lowercase()) {
            Some(Slot::Module(i)) => Some(*i),
            _ => None,
        }
    }

    /// Module by identifier.
    pub fn module(&self, identifier: &str) -> Option<&UpgradeModule> {
        self.module_index(identifier).map(|i| &self.modules[i])
    }

    /// Category by identifier.
    pub fn category(&self, identifier: &str) -> Option<&UpgradeCategory> {
        match self.ids.get(&identifier.trim().to_ascii_lowercase()) {
            Some(Slot::Category(i)) => Some(&self.categories[*i]),
            _ => None,
        }
    }

    /// The module's categories that exist (unknown ones are skipped).
    pub fn resolved_categories<'a>(
        &'a self,
        m: &'a UpgradeModule,
    ) -> impl Iterator<Item = &'a UpgradeCategory> + 'a {
        m.categories.iter().filter_map(|c| self.category(c))
    }

    /// Wall module (§4.1): every resolved category is a wall category (true
    /// for a module without one).
    pub fn is_wall_module(&self, m: &UpgradeModule) -> bool {
        self.resolved_categories(m).all(|c| c.wall)
    }
}

/// Builds the registry from loaded package files.
pub fn build_from_reports(
    selected: &[crate::ContentPackage],
    reports: &[crate::PackageLoadReport],
    installed: &[crate::ContentPackage],
    install_root: &std::path::Path,
    resolver: &abyssal_platform::CaseInsensitiveResolver,
) -> UpgradePrefabs {
    type Resolver<'a> = Box<dyn Fn(&str) -> Option<std::path::PathBuf> + 'a>;
    let resolvers: Vec<Resolver<'_>> = selected
        .iter()
        .map(|owner| {
            let f: Resolver<'_> = Box::new(move |raw: &str| {
                let wanted = crate::ContentPath::new(raw)
                    .resolve(owner, install_root, installed)
                    .ok()?;
                resolver.resolve(&wanted).map(|r| r.path)
            });
            f
        })
        .collect();
    let mut files = Vec::new();
    for report in reports {
        for (entry, result) in &report.files {
            if !entry.kind.eq_ignore_ascii_case("upgrademodules") {
                continue;
            }
            let Ok(loaded) = result else { continue };
            let Some(doc) = &loaded.document else {
                continue;
            };
            files.push(UpgradeFile {
                root: &doc.root,
                priority: report.package,
                resolve: resolvers[report.package].as_ref(),
            });
        }
    }
    UpgradePrefabs::build(&files)
}

// ---------------------------------------------------------------------------
// §5 modifiers.

/// A property value as the modifier maths sees it (§5.1).
#[derive(Debug, Clone, PartialEq)]
pub enum PropValue {
    /// A number (float, or an integer property read as float).
    Number(f32),
    /// A boolean.
    Bool(bool),
    /// Anything else (vectors, colours, strings, unparsable saved text).
    Text(String),
}

/// The result of applying a modifier (§5.1).
#[derive(Debug, Clone, PartialEq)]
pub enum ModifierResult {
    /// A number to convert to the property's type.
    Number(f32),
    /// A boolean.
    Bool(bool),
    /// The property stays unchanged (Abyssal: the original throws or
    /// writes 0 into a non-numeric property; reported as a warning).
    Unchanged(String),
}

/// Applies a modifier text to an original value at `level` (§5.1–§5.3),
/// in 32-bit floats in the original's order.
pub fn apply_modifier(modifier: &str, original: &PropValue, level: i32) -> ModifierResult {
    if modifier.is_empty() {
        return ModifierResult::Unchanged("empty modifier".to_owned());
    }
    match original {
        PropValue::Bool(_) => match values::parse_bool(modifier.trim()) {
            Ok(b) => ModifierResult::Bool(b),
            // §5.1: a console warning and the number 0, i.e. false.
            Err(_) => ModifierResult::Bool(false),
        },
        PropValue::Text(t) => {
            // Saved originals that are neither number nor bool (e.g. `INF`)
            // give the number 0 (§9, §14).
            if t.trim().is_empty() {
                ModifierResult::Unchanged("non-numeric property".to_owned())
            } else {
                ModifierResult::Number(0.0)
            }
        }
        PropValue::Number(v) => {
            let v = *v;
            if level == 0 {
                return ModifierResult::Number(v);
            }
            let n = level as f32;
            if modifier.ends_with('%') {
                let p = parse_percentage(modifier) as f32;
                let t = p / 100.0;
                let t = t * n;
                let t = 1.0 + t;
                return ModifierResult::Number(t * v);
            }
            let first = modifier.chars().next().unwrap_or(' ');
            if !matches!(first, '=' | '/' | '*' | 'x' | '-' | '+') {
                return ModifierResult::Number(0.0);
            }
            let m = if modifier.chars().count() > 1 {
                parse_float_number(modifier[first.len_utf8()..].trim()).unwrap_or(v)
            } else {
                1.0
            };
            ModifierResult::Number(match first {
                '+' => v + m * n,
                '-' => v - m * n,
                '*' | 'x' => v * (m * n),
                '/' => v / (m * n),
                _ => m,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;
    use std::path::PathBuf;

    fn none(_: &str) -> Option<PathBuf> {
        None
    }

    fn build(docs: &[(&Document, usize)]) -> UpgradePrefabs {
        let files: Vec<UpgradeFile<'_>> = docs
            .iter()
            .map(|(d, p)| UpgradeFile {
                root: &d.root,
                priority: *p,
                resolve: &none,
            })
            .collect();
        UpgradePrefabs::build(&files)
    }

    const FILE: &str = r#"<UpgradeModules>
      <UpgradeCategory name="" identifier="walls" wallupgrade="true"/>
      <UpgradeCategory nameidentifier="hdr" identifier="devices" items="junctionbox, Battery"/>
      <UpgradeCategory identifier="weapons" items="turret"/>
      <UpgradeModule identifier="wallhp" maxlevel="6" categories="walls">
        <Price baseprice="2000" increaselow="+0%" increasehigh="+400%"/>
        <ResourceCost item="steel" amount="5" levels="1-2"/>
        <Structure maxhealth="+20%" crushdepth="+15%"/>
        <MaxLevel tier="1" level="2"/>
        <MaxLevel tier="2" level="4"/>
      </UpgradeModule>
      <UpgradeModule identifier="cap" maxlevel="3" categories="devices,nosuch">
        <Price baseprice="100"/>
        <PowerContainer capacity="+20%"/>
        <MaxLevel tier="1" level="1"/>
        <MaxLevel tier="2" level="2"/>
        <MaxLevel class="Transport" level="+1"/>
      </UpgradeModule>
      <UpgradeModule identifier="scanner" maxlevel="0" categories="devices">
        <Sonar hasmineralscanner="True"/>
        <MaxLevel class="Scout" level="+1"/>
        <MaxLevel class="Transport" level="+1"/>
      </UpgradeModule>
      <UpgradeModule identifier="nocat" categories="nosuch"><Item healthmultiplier="+0.2"/><Item foo="+1"/></UpgradeModule>
    </UpgradeModules>"#;

    #[test]
    fn categories_modules_and_defaults() {
        let doc = Document::parse(FILE).expect("xml");
        let r = build(&[(&doc, 0)]);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(r.categories.len(), 3);
        assert_eq!(r.modules.len(), 4);
        let devices = r.category("DEVICES").expect("devices");
        assert_eq!(devices.name_key(), "hdr");
        assert!(devices.accepts_prefab("x", &["battery".into()], &[]));
        assert!(devices.accepts_prefab("JunctionBox", &[], &[]));
        assert!(devices.accepts_prefab("x", &[], &["devices".into()]));
        assert!(!devices.accepts_prefab("x", &[], &[]));
        assert!(
            r.category("weapons")
                .is_some_and(|c| c.show_in_customize_tab)
        );
        let wall = r.module("wallhp").expect("wallhp");
        assert!(r.is_wall_module(wall));
        assert_eq!(wall.price.map(|p| p.increase_high), Some(400));
        assert_eq!(wall.resource_costs[0].levels, (1, 2));
        let cap = r.module("cap").expect("cap");
        assert!(!r.is_wall_module(cap));
        assert_eq!(r.resolved_categories(cap).count(), 1, "unknown skipped");
        let nocat = r.module("nocat").expect("nocat");
        assert!(r.is_wall_module(nocat), "no category = wall module");
        assert_eq!(nocat.targets.len(), 1, "duplicate root targets merged");
        assert_eq!(nocat.targets[0].properties.len(), 2);
        assert_eq!(nocat.max_level, 1, "default max level");
        assert_eq!(nocat.name_key(), "UpgradeName.nocat");
    }

    #[test]
    fn max_level_per_tier_and_class() {
        let doc = Document::parse(FILE).expect("xml");
        let r = build(&[(&doc, 0)]);
        let cap = r.module("cap").expect("cap");
        use SubClass::*;
        let ml = |t, c| cap.max_level_for(t, c, 0, 0);
        assert_eq!(ml(1, Attack), 1);
        assert_eq!(ml(2, Attack), 2);
        assert_eq!(ml(3, Attack), 3);
        assert_eq!(ml(1, Transport), 2, "Set before Increase");
        assert_eq!(ml(0, Attack), 1, "tier clamped to 1");
        let sc = r.module("scanner").expect("scanner");
        assert_eq!(sc.max_level_for(2, Attack, 0, 0), 0);
        assert_eq!(sc.max_level_for(2, Scout, 0, 0), 1);
        assert_eq!(sc.max_level_for(1, Transport, 0, 0), 1);
        assert_eq!(cap.max_level_for(1, Attack, 0, 2), 2, "tier override");
    }

    #[test]
    fn errors_overrides_and_clear() {
        let bad = Document::parse(
            r#"<UpgradeModules><Foo/><UpgradeModule identifier=""/><UpgradeModule identifier="m"><MaxLevel tier="1"/></UpgradeModule></UpgradeModules>"#,
        )
        .expect("xml");
        let r = build(&[(&bad, 1)]);
        assert_eq!(r.errors.len(), 3, "{:?}", r.errors);
        let core = Document::parse(FILE).expect("xml");
        let ov = Document::parse(
            r#"<Override><UpgradeModule identifier="cap" maxlevel="9" categories="devices"/></Override>"#,
        )
        .expect("xml");
        let r = build(&[(&core, 0), (&ov, 1)]);
        assert_eq!(r.module("cap").map(|m| m.max_level), Some(9));
        assert_eq!(r.module_index("cap"), Some(1), "position kept");
        let dup = Document::parse(
            r#"<UpgradeModules><UpgradeCategory identifier="walls"/></UpgradeModules>"#,
        )
        .expect("xml");
        assert_eq!(build(&[(&core, 0), (&dup, 1)]).errors.len(), 1);
        let clear = Document::parse(
            r#"<UpgradeModules><Clear/><UpgradeCategory identifier="only"/></UpgradeModules>"#,
        )
        .expect("xml");
        let r = build(&[(&core, 0), (&clear, 1)]);
        assert_eq!(r.categories.len(), 1);
        assert!(r.modules.is_empty());
    }

    #[test]
    fn percentages() {
        assert_eq!(parse_percentage("+20%"), 20);
        assert_eq!(parse_percentage("-8%"), -8);
        assert_eq!(parse_percentage("20%"), 20);
        assert_eq!(parse_percentage("+0%"), 0);
        assert_eq!(parse_percentage("+2.5%"), 1);
        assert_eq!(parse_percentage("%"), 1);
        assert_eq!(parse_percentage(""), 1);
        assert_eq!(parse_percentage("  "), 1);
        assert_eq!(parse_percentage("5.0"), 5);
        assert_eq!(parse_percentage("7"), 7);
    }

    #[test]
    fn modifier_forms() {
        let n = |m: &str, v: f32, l: i32| match apply_modifier(m, &PropValue::Number(v), l) {
            ModifierResult::Number(x) => x,
            other => panic!("{other:?}"),
        };
        assert_eq!(n("+20%", 500.0, 2), 700.0);
        assert_eq!(n("+10%", 1.7, 2), 2.040_000_2);
        assert_eq!(n("-10%", 0.15, 2), 0.120_000_005);
        assert_eq!(n("+0.2", 1.0, 2), 1.4);
        assert_eq!(n("-5", 10.0, 3), -5.0);
        assert_eq!(n("*1.1", 100.0, 3), 330.000_03);
        assert_eq!(n("x2", 3.0, 2), 12.0);
        assert_eq!(n("/2", 8.0, 2), 2.0);
        assert_eq!(n("=7", 8.0, 3), 7.0);
        assert_eq!(n("7", 8.0, 1), 0.0, "no prefix, no %");
        assert_eq!(n("+", 8.0, 2), 10.0, "bare + means m = 1");
        assert_eq!(n("+abc", 8.0, 1), 16.0, "parse failure: m = v");
        assert_eq!(n("+20%", 500.0, 0), 500.0, "level 0 unchanged");
        assert_eq!(n("+20%", 500.0, -1), 400.0, "negative level");
        assert_eq!(n("+15%", 3500.0, 2), 4550.0);
        assert_eq!(n("+15%", 3500.0, 6), 6_650.000_5);
        let b = |m: &str, l: i32| apply_modifier(m, &PropValue::Bool(false), l);
        assert_eq!(
            b("True", 0),
            ModifierResult::Bool(true),
            "bools at level 0 too"
        );
        assert_eq!(b(" false ", 1), ModifierResult::Bool(false));
        assert_eq!(b("+1", 1), ModifierResult::Bool(false));
        assert_eq!(
            apply_modifier("+20%", &PropValue::Text("INF".into()), 1),
            ModifierResult::Number(0.0)
        );
        assert!(matches!(
            apply_modifier("", &PropValue::Number(1.0), 1),
            ModifierResult::Unchanged(_)
        ));
    }
}
