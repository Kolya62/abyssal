// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a running round has changed in the submarine's document: the state
//! of item components (doors, reactor, batteries, pumps, lights, memory,
//! labels, wiring, circuit boxes, …) and of hulls (water, oxygen, decals,
//! ballast flora), in the text a save writes.
//!
//! Only state is reported, never tuning values: those read back with
//! upgrades and quality already applied, and writing them would apply them
//! twice after loading.
//!
//! Rules: `docs/specs/submarine-format.md` §4.9 step 3b and 3c.

use abyssal_xml::Element;
use abyssal_xml::format::{bool_s, float_s};
use bevy_ecs::prelude::{Entity, World};

use super::Simulation;
use super::crew::{CrewState, OrderTarget};
use super::effects::props::{self, Value};
use super::effects::target::{self, Target};
use super::fabricators::run::ItemQuality;
use super::fabricators::{DeconstructorState, FabState, FabricatorState};
use super::gardening::{self, Plant, Planter};
use super::genetics::Gene;
use super::interaction::ItemInteract;
use super::inventory::{Inventories, Inventory, InventoryDefs};
use super::machines::reactor::ReactorState;
use super::machines::sonar::SonarState;
use super::misc_items::{MiscKind, MiscParts};
use super::power::{PowerGroup, PowerNet, Role};
use super::signals::logic::{Logic, LogicParts};
use super::walls::WallState;
use super::water::HullState;
use super::{EntityIndex, GameId, ItemRef};
use crate::EntityId;

/// One attribute of a component element.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveAttr {
    /// Name as the original writes it.
    pub name: String,
    /// Value text.
    pub value: String,
    /// The value a missing attribute stands for.
    pub default: &'static str,
    /// Repeats another attribute: corrected where it is written, never
    /// added.
    pub companion: bool,
}

/// The state of one component of an item.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LiveComponent {
    /// Index among the item's components.
    pub component: usize,
    /// Element name as spelled in the prefab.
    pub name: String,
    /// Attributes to set.
    pub attributes: Vec<LiveAttr>,
    /// Attributes that are gone unless listed above.
    pub cleared: Vec<&'static str>,
    /// Child elements that replace those of the named kinds.
    pub children: Option<LiveChildren>,
}

/// Replaced children of a component element.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveChildren {
    /// Element names that are replaced (lower case).
    pub replaces: &'static [&'static str],
    /// The new elements. Ids of items in them are runtime ids.
    pub elements: Vec<Element>,
}

/// The state of a hull.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveHull {
    /// Water volume.
    pub water: f32,
    /// Oxygen amount.
    pub oxygen: f32,
    /// `<decal>` elements.
    pub decals: Vec<Element>,
    /// `backgroundsections`: the painted cells.
    pub paint: String,
    /// The ballast flora growing from it. Ids in it are runtime ids.
    pub flora: Option<Element>,
}

/// Saved state read through the property table: component (lower case),
/// property as written, default.
const PROPERTIES: &[(&str, &str, &str)] = &[
    ("door", "IsOpen", "False"),
    ("door", "Stuck", "0"),
    ("door", "IsStuck", "False"),
    // `IsActive` is the same switch and is applied after `IsOn`.
    ("lightcomponent", "IsOn", "False"),
    ("lightcomponent", "IsActive", "False"),
    ("pump", "FlowPercentage", "0"),
    ("pump", "IsOn", "True"),
    ("pump", "IsActive", "False"),
    ("pump", "Disabled", "False"),
    ("deconstructor", "IsActive", "False"),
    ("fabricator", "IsActive", "False"),
    ("powercontainer", "Charge", "0"),
    ("powercontainer", "RechargeSpeed", "0"),
    ("relaycomponent", "IsOn", "True"),
    ("steering", "AutoPilot", "False"),
    ("steering", "MaintainPos", "False"),
    ("steering", "LevelStartSelected", "False"),
    ("steering", "LevelEndSelected", "False"),
];

fn text_of(v: &Value) -> Option<String> {
    Some(match v {
        Value::Float(f) => float_s(*f),
        Value::Int(i) => i.to_string(),
        Value::Bool(b) => bool_s(*b).to_owned(),
        Value::Text(t) => t.clone(),
        _ => return None,
    })
}

fn color_text(c: [u8; 4]) -> String {
    format!("{},{},{},{}", c[0], c[1], c[2], c[3])
}

struct Attrs(Vec<LiveAttr>);

impl Attrs {
    fn text(&mut self, name: impl Into<String>, value: impl Into<String>, default: &'static str) {
        self.0.push(LiveAttr {
            name: name.into(),
            value: value.into(),
            default,
            companion: false,
        });
    }

    fn float(&mut self, name: &str, value: f32) {
        self.text(name, float_s(value), "0");
    }

    fn outputs(&mut self, output: &str, false_output: &str) {
        self.text("Output", output, "1");
        self.text("FalseOutput", false_output, "0");
    }

    fn flag(&mut self, name: &str, value: bool, default: &'static str) {
        self.text(name, bool_s(value), default);
    }
}

fn logic(world: &World, e: Entity, k: usize) -> Option<&Logic> {
    world
        .get::<LogicParts>(e)?
        .0
        .iter()
        .find(|s| s.component == k)
        .map(|s| &s.kind)
}

/// Components whose state the property table does not read.
fn own_state(world: &World, e: Entity, k: usize, kind: &str, out: &mut Attrs) {
    match kind {
        "reactor" => {
            if let Some(r) = world.get::<ReactorState>(e).filter(|r| r.component == k) {
                out.flag("PowerOn", r.power_on, "False");
                out.flag("AutoTemp", r.auto_temp || r.ai_user().is_some(), "False");
                out.flag("LastUserWasPlayer", r.last_user_was_player, "False");
                out.float("Temperature", r.temperature());
                out.float("FissionRate", r.fission_rate());
                out.float("TurbineOutput", r.turbine_output());
                out.float("TargetFissionRate", r.target_fission_rate);
                out.float("TargetTurbineOutput", r.target_turbine_output);
                out.float("CorrectTurbineOutput", r.correct_turbine_output);
            }
        }
        "singularityreactor" => {
            if let Some(r) = world.get::<ReactorState>(e).filter(|r| r.component == k) {
                out.flag("PowerOn", r.power_on, "False");
                out.flag("AutoTemp", r.auto_temp || r.ai_user().is_some(), "False");
                out.flag("LastUserWasPlayer", r.last_user_was_player, "False");
                out.float("FeedingRate", r.fission_rate());
                out.float("ContainmentRate", r.containment());
                out.float("TargetFeedingRate", r.target_fission_rate);
                out.float("TargetContainmentRate", r.target_containment());
            }
        }
        "itemcatalogblueprint" => {
            for (name, text) in super::misc_items::furnishing::saved_attributes(world, e) {
                out.text(name, text, "");
            }
        }
        "itemcatalog" => {
            let parts = world.get::<MiscParts>(e);
            for p in parts.iter().flat_map(|p| &p.0).filter(|p| p.component == k) {
                if let MiscKind::Catalog(c) = &p.kind {
                    out.text("OriginalLevelSeed", c.seed.clone(), "");
                }
            }
        }
        "singularitycomponent" => {
            if let Some(s) = super::misc_items::singularity::strength(world, e) {
                out.float("Strength", s);
            }
        }
        "lightcomponent" => {
            if let Some(Logic::Light(l)) = logic(world, e, k) {
                out.text("LightColor", color_text(l.color), "255,255,255,255");
            }
        }
        "sonar" => {
            if let Some(s) = world.get::<SonarState>(e).filter(|s| s.component == k) {
                out.flag("UseMineralScanner", s.use_mineral_scanner, "True");
            }
        }
        "holdable" => {
            if let Some(i) = world.get::<ItemInteract>(e) {
                out.flag("Attached", i.attached, "False");
            }
        }
        "quality" => {
            let q = world.get::<ItemQuality>(e).map_or(0, |q| q.0);
            out.text("QualityLevel", q.to_string(), "0");
        }
        "fabricator" => {
            if let Some(f) = world.get::<FabricatorState>(e).filter(|f| f.component == k) {
                out.text("AmountToFabricate", f.amount_to_fabricate.to_string(), "1");
                let making = f.recipe.filter(|_| f.state != FabState::Stopped);
                if let Some(t) = making.and_then(|r| f.table.iter().find(|t| t.hash == r)) {
                    let target = world
                        .get_resource::<InventoryDefs>()
                        .and_then(|d| d.0.get(t.prefab))
                        .map_or_else(String::new, |d| d.identifier.clone());
                    out.text("fabricateditemidentifier", target, "");
                    out.float("savedtimeuntilready", f.time_until_ready);
                    out.float("savedrequiredtime", f.required_time);
                }
            }
        }
        "deconstructor" => {
            if let Some(d) = world
                .get::<DeconstructorState>(e)
                .filter(|d| d.component == k)
            {
                out.flag("DeconstructItemsSimultaneously", d.simultaneous, "False");
            }
        }
        "entityspawnercomponent" => {
            let parts = world.get::<MiscParts>(e);
            for p in parts.iter().flat_map(|p| &p.0).filter(|p| p.component == k) {
                if let MiscKind::Spawner(s) = &p.kind {
                    out.flag("CanSpawn", s.on, "True");
                }
            }
        }
        "infestableventcomponent" => {
            let parts = world.get::<MiscParts>(e);
            for p in parts.iter().flat_map(|p| &p.0).filter(|p| p.component == k) {
                if let MiscKind::Nest(n) = &p.kind {
                    out.flag("IsInfested", n.infested, "False");
                    out.float("InfestationProgress", n.progress);
                }
            }
        }
        "turretcontrolpanel" => {
            let parts = world.get::<MiscParts>(e);
            for p in parts.iter().flat_map(|p| &p.0).filter(|p| p.component == k) {
                if let MiscKind::GunPanel(p) = &p.kind {
                    out.float("RotationDeg", p.rotation);
                }
            }
        }
        "growable" => {
            if let Some(p) = world.get::<Plant>(e).filter(|p| p.def.component == k) {
                for (name, value, default) in gardening::save::save_plant(p) {
                    out.text(name, value, default);
                }
            }
        }
        "planter" => {
            if let Some(p) = world.get::<Planter>(e).filter(|p| p.def.component == k) {
                for (name, value, default) in gardening::save::save_planter(p) {
                    out.text(name, value, default);
                }
            }
        }
        "geneticmaterial" => {
            if let Some(g) = world.get::<Gene>(e).filter(|g| g.def.component == k) {
                for (name, value, default) in g.saved() {
                    out.text(name, value, default);
                }
            }
        }
        "itemcontainer" => {
            let store = world.get_resource::<Inventories>();
            let container = store.zip(world.get::<GameId>(e)).and_then(|(s, id)| {
                let all = s.owned_by(id.0).iter().filter_map(|i| s.get(*i));
                all.into_iter().find(|i| {
                    i.container()
                        .is_some_and(|c| c.def.component == k && c.def.spawn_with_id_once)
                })
            });
            if let Some(c) = container.and_then(Inventory::container) {
                out.flag("AlwaysContainedItemsSpawned", c.spawned, "False");
            }
        }
        "itemlabel" => {
            let parts = world.get::<MiscParts>(e);
            for p in parts.iter().flat_map(|p| &p.0).filter(|p| p.component == k) {
                if let MiscKind::Label(l) = &p.kind {
                    out.text("Text", l.text.clone(), "");
                    out.text("TextColor", color_text(l.color), "0,0,0,255");
                }
            }
        }
        _ => {}
    }
    match logic(world, e, k) {
        Some(Logic::Memory(m)) => out.text("Value", m.value.clone(), ""),
        // What signals set (`signal-components.md`).
        Some(Logic::Gate(g)) => out.outputs(&g.output, &g.false_output),
        Some(Logic::Compare(c)) => out.outputs(&c.output, &c.false_output),
        Some(Logic::SignalCheck(c)) => {
            out.outputs(&c.output, &c.false_output);
            out.text("TargetSignal", c.target.clone(), "");
        }
        Some(Logic::Regex(r)) => out.outputs(&r.output, &r.false_output),
        Some(Logic::Modulo { modulus }) => out.text("Modulus", float_s(*modulus), "1"),
        Some(Logic::Pow { exponent }) => out.text("Exponent", float_s(*exponent), "1"),
        Some(Logic::Delay(d)) => out.text("Delay", float_s(d.delay), "1"),
        Some(Logic::Oscillator(o)) => {
            out.text("Frequency", float_s(o.frequency), "1");
            out.text("OutputType", o.type_text(), "Pulse");
        }
        Some(Logic::Selector(s)) => {
            out.text("SelectedConnection", s.selected.to_string(), "0");
        }
        Some(Logic::Wifi(w)) => {
            out.text("Channel", w.channel.to_string(), "0");
            let memory: Vec<String> = w.channel_memory.iter().map(i32::to_string).collect();
            out.text("channelmemory", memory.join(","), "");
        }
        Some(Logic::CustomInterface(c)) => {
            let states: Vec<&str> = c.elements.iter().map(|x| bool_s(x.state)).collect();
            out.text("ElementStates", states.join(","), "");
            let signals: Vec<&str> = c.elements.iter().map(|x| x.signal.as_str()).collect();
            out.text("Signals", signals.join(";"), "");
        }
        Some(Logic::Terminal(t)) => {
            out.flag("WelcomeMessageDisplayed", t.welcome_displayed, "False");
            for (n, line) in t.history.iter().enumerate() {
                out.text(format!("msg{n}"), line.text.clone(), "");
                let [r, g, b, a] = line.color;
                out.text(
                    format!("color{n}"),
                    format!("#{r:02X}{g:02X}{b:02X}{a:02X}"),
                    "",
                );
                if line.welcome {
                    out.text(format!("welcomemessage{n}"), "true", "false");
                }
            }
        }
        _ => {}
    }
}

/// Child elements that are state.
fn own_children(world: &World, e: Entity, k: usize, kind: &str) -> Option<LiveChildren> {
    if let Some(p) = world.get::<Plant>(e).filter(|p| p.def.component == k) {
        return Some(LiveChildren {
            replaces: &["vine"],
            elements: gardening::save::save_vines(p),
        });
    }
    if kind != "powerdistributor" {
        return None;
    }
    let net = world.get_resource::<PowerNet>()?;
    let item = net
        .items()
        .get(net.item_index(world.get::<GameId>(e)?.0)?)?;
    let dev = item
        .devices
        .iter()
        .filter_map(|d| net.devices().get(*d))
        .find(|d| d.component == k)?;
    let Role::Distributor(_, distributor) = &dev.role else {
        return None;
    };
    // `power.md` §9: a group without a name shows its number, and is
    // written without one.
    let group = |g: &PowerGroup| {
        let mut attributes = vec![("ratio".to_owned(), float_s(g.ratio()))];
        if let Some(name) = &g.name {
            attributes.insert(0, ("name".to_owned(), name.clone()));
        }
        Element {
            name: "PowerGroup".to_owned(),
            attributes,
            ..Element::default()
        }
    };
    let changed = |g: &PowerGroup| g.name.is_some() || g.ratio() != 1.0;
    Some(LiveChildren {
        replaces: &["powergroup"],
        elements: if distributor.groups.iter().any(changed) {
            distributor.groups.iter().map(group).collect()
        } else {
            Vec::new()
        },
    })
}

/// Item properties that status effects set and the original saves
/// (`status-effects.md` §16.9): name as it writes it.
const SET_BY_EFFECTS: &[&str] = &[
    "DescriptionTag",
    "SpriteColor",
    "SpriteDepth",
    "NonInteractable",
    "InvulnerableToDamage",
    "AllowStealing",
];

impl Simulation {
    /// The attributes of an item that a round can change, besides its place,
    /// condition and tags.
    pub fn live_item(&self, id: EntityId) -> Vec<LiveAttr> {
        let world = self.world();
        let Some(e) = world.resource::<EntityIndex>().get(id) else {
            return Vec::new();
        };
        let mut out = Attrs(Vec::new());
        let (ignored, deconstruct) = self.item_marks(id);
        out.flag("OrderedToBeIgnored", ignored, "False");
        out.flag("markedfordeconstruction", deconstruct, "False");
        if let Some(d) = world.get::<super::repair::Durability>(e) {
            let m = float_s(d.repair_multiplier);
            out.text("MaxRepairConditionMultiplier", m, "1");
        }
        for name in SET_BY_EFFECTS {
            let key = (Target::Item(e), name.to_ascii_lowercase());
            let set = world
                .get_resource::<super::effects::PropBags>()
                .and_then(|b| b.0.get(&key));
            let text = set.and_then(|v| match v {
                Value::Color(c) => Some(color_text(*c)),
                v => text_of(v),
            });
            if let Some(t) = text {
                // Written whatever the element had before.
                out.text(*name, t, "");
            }
        }
        out.0
    }

    /// The state a round can change, for every component of an item in
    /// component order (no attributes: nothing of it changes).
    pub fn live_components(&self, id: EntityId) -> Vec<LiveComponent> {
        let world = self.world();
        let Some(e) = world.resource::<EntityIndex>().get(id) else {
            return Vec::new();
        };
        if world.get::<ItemRef>(e).is_none() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for k in 0u16.. {
            let Some(name) = target::component_name(world, e, k) else {
                break;
            };
            let kind = name.to_ascii_lowercase();
            let mut attrs = Attrs(Vec::new());
            for &(_, property, default) in PROPERTIES.iter().filter(|(c, ..)| *c == kind) {
                let lower = property.to_ascii_lowercase();
                if let Some(v) = props::read(world, Target::Component(e, k), &lower)
                    && let Some(text) = text_of(&v)
                {
                    attrs.text(property, text, default);
                    if let Some(a) = attrs.0.last_mut() {
                        a.companion = property == "IsActive"
                            && ["lightcomponent", "pump"].contains(&kind.as_str());
                    }
                }
            }
            own_state(world, e, usize::from(k), &kind, &mut attrs);
            // What a mod keeps of its own component.
            let of_a_mod = super::mod_components::kept(world, e, usize::from(k));
            for (name, value) in of_a_mod.into_iter().flat_map(|el| &el.attributes) {
                attrs.text(name.clone(), value.clone(), "");
            }
            // What players have changed by name and nothing above knows.
            let edited = world.get_resource::<super::net::properties::Edited>();
            for (name, text) in edited.map_or_else(Vec::new, |all| all.saved(e, usize::from(k))) {
                if !attrs.0.iter().any(|a| a.name.eq_ignore_ascii_case(name)) {
                    attrs.text(name, text, "");
                }
            }
            out.push(LiveComponent {
                component: usize::from(k),
                name,
                attributes: attrs.0,
                cleared: if kind == "fabricator" {
                    vec![
                        "fabricateditemidentifier",
                        "savedtimeuntilready",
                        "savedrequiredtime",
                    ]
                } else {
                    Vec::new()
                },
                children: own_children(world, e, usize::from(k), &kind),
            });
        }
        out
    }

    /// Gives an item created from a save the state of its gene, plant or
    /// planter.
    pub fn load_growth(&mut self, id: EntityId, saved: &Element) {
        let world = self.world_mut();
        let Some(e) = world.resource::<EntityIndex>().get(id) else {
            return;
        };
        if let Some(el) = saved.child("GeneticMaterial")
            && let Some(mut g) = world.get_mut::<Gene>(e)
        {
            g.load(el);
        }
        if let Some(el) = saved.child("Growable")
            && let Some(mut p) = world.get_mut::<Plant>(e)
        {
            gardening::save::load_plant(&mut p, el);
        }
        if let Some(el) = saved.child("Planter")
            && let Some(mut p) = world.get_mut::<Planter>(e)
        {
            gardening::save::load_planter(&mut p, el);
        }
    }

    /// The state of a hull (`submarine-format.md` §3.4).
    pub fn live_hull(&self, id: EntityId) -> Option<LiveHull> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(id)?;
        let h = world.get::<HullState>(e)?;
        Some(LiveHull {
            water: h.water,
            oxygen: h.oxygen,
            decals: self.save_hull_decals(id),
            paint: self.save_hull_paint(id),
            flora: self.save_ballast_flora(id),
        })
    }

    /// Damaged or ignored sections of a wall: index, damage, ordered to be
    /// ignored. `None` for anything that is not a wall with a body.
    pub fn live_wall(&self, id: EntityId) -> Option<Vec<(usize, f32, bool)>> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(id)?;
        let wall = world.get::<WallState>(e)?;
        let ignored = |i: usize| {
            world.get_resource::<CrewState>().is_some_and(|c| {
                c.ignored.contains(&OrderTarget::WallSection {
                    wall: id,
                    section: i,
                })
            })
        };
        Some(
            wall.sections
                .iter()
                .enumerate()
                .map(|(i, s)| (i, s.damage, ignored(i)))
                .filter(|&(_, damage, ignored)| damage > 0.0 || ignored)
                .collect(),
        )
    }

    /// The saved contents of a circuit box item (`circuit-box.md` §9.1).
    pub fn live_circuit_box(&self, id: EntityId) -> Option<Element> {
        super::wiring::circuit_box::save_element(self.world(), id)
    }
}
