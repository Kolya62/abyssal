// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Properties by original name: the readable and writable properties of
//! every target kind, with the original's types and setter semantics.
//! Rules: `docs/specs/status-effects.md` §6.2–§6.5, §16.9;
//! `docs/specs/conditionals.md` §5.2, §11.
//!
//! Two layers:
//! - **modelled** properties read and write the simulation's state through
//!   its setters (item condition, power, doors, pumps, reactors, steering,
//!   sonar, character health and oxygen, hull oxygen …);
//! - **bag** properties: names the original has on that target kind but the
//!   simulation does not model yet (`indestructible`, `hideface`,
//!   `holdpos`, …). They keep the value an effect wrote and start from the
//!   prefab element's attribute, else the original's default.
//!
//! Anything else is "not found" (no change; conditionals give their neutral
//! answer), never an error (§6.2).

use abyssal_content::status_effects::PropRead;
use abyssal_xml::{color, values};
use bevy_ecs::prelude::{Entity, World};

use super::target::{self, Target};
use super::{PropBags, SpeedStack};
use crate::sim::characters::health::{CauseOfDeath, CauseOfDeathType, Healths};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::components::{GameId, ItemCondition, ItemRef, SubIndex};
use crate::sim::doors::DoorState;
use crate::sim::inventory::{Inventories, Placements};
use crate::sim::items::{ItemParts, Part};
use crate::sim::machines::{
    PumpState, ReactorState, SonarState, SteeringState, VentState, devices::DevicePart,
};
use crate::sim::power::{PowerNet, Role};
use crate::sim::signals::logic::{Logic, LogicParts};
use crate::sim::water::HullState;
use crate::sim::weapons;

/// A property value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `float`.
    Float(f32),
    /// `int`.
    Int(i32),
    /// `bool`.
    Bool(bool),
    /// Strings, identifiers and enum member names.
    Text(String),
    /// `Vector2`.
    Vec2([f32; 2]),
    /// `Color` (RGBA bytes).
    Color([u8; 4]),
    /// A reference property holding nothing (else [`Value::Text`] with the
    /// referenced object's text form).
    Null,
}

/// A property's type (§6.4 conversions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropType {
    /// `float`.
    Float,
    /// `int`.
    Int,
    /// `bool`.
    Bool,
    /// `string` (also identifiers).
    Text,
    /// `Vector2`.
    Vec2,
    /// `Color`.
    Color,
    /// An enum with these member names.
    Enum(&'static [&'static str]),
    /// A reference (read-only).
    Reference,
}

impl Value {
    /// The value as conditionals read it.
    pub fn to_read(&self) -> PropRead {
        match self {
            Self::Float(f) => PropRead::Float(*f),
            Self::Int(i) => PropRead::Int(*i),
            Self::Bool(b) => PropRead::Bool(*b),
            Self::Text(s) => PropRead::Text(s.clone()),
            Self::Vec2([x, y]) => PropRead::Text(format!("{{X:{x} Y:{y}}}")),
            Self::Color([r, g, b, a]) => PropRead::Text(format!("{{R:{r} G:{g} B:{b} A:{a}}}")),
            Self::Null => PropRead::Null,
        }
    }

    /// Float view (int properties converted).
    pub fn as_f32(&self) -> Option<f32> {
        match self {
            Self::Float(f) => Some(*f),
            Self::Int(i) => Some(*i as f32),
            _ => None,
        }
    }
}

const TEAMS: &[&str] = &["None", "Team1", "Team2", "FriendlyNPC"];

/// A bag property: name, type, default.
type Bag = (&'static str, PropType, BagDefault);

/// Defaults of bag properties.
#[derive(Debug, Clone, Copy)]
enum BagDefault {
    F(f32),
    I(i32),
    B(bool),
    S(&'static str),
    V([f32; 2]),
    C([u8; 4]),
}

impl BagDefault {
    fn value(self) -> Value {
        match self {
            Self::F(f) => Value::Float(f),
            Self::I(i) => Value::Int(i),
            Self::B(b) => Value::Bool(b),
            Self::S(s) => Value::Text(s.to_owned()),
            Self::V(v) => Value::Vec2(v),
            Self::C(c) => Value::Color(c),
        }
    }
}

use BagDefault::{B, C, F, I, S, V};
use PropType as T;

/// Item properties not modelled yet (`Item` class, §16.9).
const ITEM_BAG: &[Bag] = &[
    ("indestructible", T::Bool, B(false)),
    ("noninteractable", T::Bool, B(false)),
    ("isdangerous", T::Bool, B(false)),
    ("descriptiontag", T::Text, S("")),
    ("dontcleanup", T::Bool, B(false)),
    ("spawnedincurrentoutpost", T::Bool, B(false)),
    ("allowstealing", T::Bool, B(true)),
    ("spritedepth", T::Float, F(0.0)),
    ("spritecolor", T::Color, C([255; 4])),
    ("indetectable", T::Bool, B(false)),
    ("quality", T::Int, I(0)),
    ("invulnerabletodamage", T::Bool, B(false)),
    ("speed", T::Float, F(0.0)),
];

/// Component properties not modelled yet, with the component element names
/// that own them (empty = every component).
const COMPONENT_BAG: &[(&[&str], Bag)] = &[
    (&[], ("canbepicked", T::Bool, B(false))),
    (&[], ("speed", T::Float, F(0.0))),
    (
        &[
            "holdable",
            "meleeweapon",
            "rangedweapon",
            "repairtool",
            "throwable",
            "pickable",
            "wearable",
        ],
        ("holdpos", T::Vec2, V([0.0; 2])),
    ),
    (
        &[
            "holdable",
            "meleeweapon",
            "rangedweapon",
            "repairtool",
            "throwable",
        ],
        ("handle1", T::Vec2, V([0.0; 2])),
    ),
    (
        &[
            "holdable",
            "meleeweapon",
            "rangedweapon",
            "repairtool",
            "throwable",
        ],
        ("handle2", T::Vec2, V([0.0; 2])),
    ),
    (
        &[
            "holdable",
            "meleeweapon",
            "rangedweapon",
            "repairtool",
            "throwable",
        ],
        ("holdangle", T::Float, F(0.0)),
    ),
    (
        &[
            "holdable",
            "meleeweapon",
            "rangedweapon",
            "repairtool",
            "throwable",
        ],
        ("cameraaimoffset", T::Float, F(0.0)),
    ),
    (
        &[
            "holdable",
            "meleeweapon",
            "rangedweapon",
            "repairtool",
            "throwable",
        ],
        ("attached", T::Bool, B(false)),
    ),
    (
        &[
            "rangedweapon",
            "meleeweapon",
            "turret",
            "electricaldischarger",
        ],
        ("reload", T::Float, F(1.0)),
    ),
    (&["lightcomponent"], ("blinkfrequency", T::Float, F(0.0))),
    (&["terminal"], ("showmessage", T::Text, S(""))),
    (&["nametag"], ("writtenname", T::Text, S(""))),
    (&["itemlabel"], ("text", T::Text, S(""))),
    (&["controller"], ("state", T::Bool, B(false))),
    (
        &["controller"],
        ("allowselectingwhenselectedbybot", T::Bool, B(true)),
    ),
    (
        &["controller", "propulsion", "repairtool"],
        ("usablein", T::Enum(&["Air", "Water", "Both"]), S("Both")),
    ),
    (
        &["fabricator", "repairable"],
        ("skillrequirementmultiplier", T::Float, F(1.0)),
    ),
    (&["fabricator"], ("fabricationspeed", T::Float, F(1.0))),
    (
        &["itemcontainer"],
        ("keepopenwhenequipped", T::Bool, B(false)),
    ),
    (
        &["itemcontainer", "connectionpanel"],
        ("locked", T::Bool, B(false)),
    ),
    (&["wificomponent"], ("jamtimer", T::Float, F(0.0))),
    (
        &["powertransfer", "junctionbox"],
        ("extraload", T::Float, F(0.0)),
    ),
    (
        &["powertransfer", "junctionbox", "repairtool"],
        ("fireprobability", T::Float, F(0.0)),
    ),
    (&["repairtool"], ("firedamage", T::Float, F(0.0))),
    (&["rope"], ("snapped", T::Bool, B(false))),
    (
        &["projectile", "propelledprojectile"],
        ("isstucktotarget", T::Bool, B(false)),
    ),
    (&["motionsensor"], ("motiondetected", T::Bool, B(false))),
    (
        &["reactor", "singularityreactor"],
        ("triggerinfographic", T::Bool, B(false)),
    ),
    // Owner: `Sonar` in the tutorial data and `tutorial-runtime.md` §3.3,
    // `Steering` in `status-effects.md` §16.9; no behaviour is specified
    // (the default is not specified either: false).
    (
        &["sonar", "steering"],
        ("useautodocking", T::Bool, B(false)),
    ),
    // `machine-interfaces.md` §6.3: the terminal's controls are off.
    (&["steering"], ("disablecontrols", T::Bool, B(false))),
    (&["scanner"], ("scantimer", T::Float, F(0.0))),
];

/// Character properties not modelled yet (`Character` class, §16.9,
/// `conditionals.md` §11).
const CHARACTER_BAG: &[Bag] = &[
    ("hideface", T::Bool, B(false)),
    ("lowpassmultiplier", T::Float, F(1.0)),
    ("obstructvisionamount", T::Float, F(0.0)),
    ("obstructvision", T::Bool, B(false)),
    ("invisibletimer", T::Float, F(0.0)),
    ("disablefocusingonentities", T::Bool, B(false)),
    ("ignoremeleeweapons", T::Bool, B(false)),
    ("camerashake", T::Float, F(0.0)),
    ("aiturretpriority", T::Float, F(1.0)),
    ("maxperceptiondistance", T::Float, F(0.0)),
    ("noise", T::Float, F(0.0)),
    ("doesbleed", T::Bool, B(true)),
    ("disablecreaturesaving", T::Bool, B(false)),
    ("usehealthwindow", T::Bool, B(true)),
    ("enabledespawn", T::Bool, B(true)),
    ("collapseeffectstrength", T::Float, F(0.0)),
    ("indetectable", T::Bool, B(false)),
    ("istraitor", T::Bool, B(false)),
    ("isplayer", T::Bool, B(false)),
    ("ispet", T::Bool, B(false)),
    ("ishusk", T::Bool, B(false)),
    ("jobidentifier", T::Text, S("")),
];

/// Limb properties not modelled yet.
const LIMB_BAG: &[Bag] = &[("alpha", T::Float, F(1.0))];

fn find_bag(list: &'static [Bag], name: &str) -> Option<&'static Bag> {
    list.iter().find(|b| b.0 == name)
}

/// The bag entry for a target, if the original has such a property there.
fn bag_of(world: &World, t: Target, name: &str) -> Option<&'static Bag> {
    match t {
        Target::Item(_) => find_bag(ITEM_BAG, name),
        Target::Component(e, k) => {
            let comp = target::component_name(world, e, k)?.to_ascii_lowercase();
            COMPONENT_BAG
                .iter()
                .find(|(owners, b)| {
                    b.0 == name && (owners.is_empty() || owners.contains(&comp.as_str()))
                })
                .map(|(_, b)| b)
        }
        Target::Character(_) => find_bag(CHARACTER_BAG, name),
        Target::Limb(..) => find_bag(LIMB_BAG, name),
        Target::Hull(_) | Target::Structure(_) => None,
    }
    .or_else(|| (name == "indetectable" && t.is_entity()).then_some(&ENTITY_INDETECTABLE))
}

const ENTITY_INDETECTABLE: Bag = ("indetectable", T::Bool, B(false));

/// Parses `text` as a value of type `ty` (generic writes, §6.4 step 4, and
/// bag initial values).
pub(crate) fn parse_as(ty: PropType, text: &str) -> Option<Value> {
    Some(match ty {
        PropType::Text => Value::Text(text.to_owned()),
        PropType::Vec2 => Value::Vec2(values::parse_vec2(text).ok()?),
        PropType::Color => Value::Color(color::parse_color_or_white(text)),
        PropType::Enum(names) => {
            let t = text.trim();
            if let Some(n) = names.iter().find(|n| n.eq_ignore_ascii_case(t)) {
                Value::Text((*n).to_owned())
            } else {
                let i: usize = t.parse().ok()?;
                Value::Text((*names.get(i)?).to_owned())
            }
        }
        PropType::Float => Value::Float(values::parse_f32(text).ok()?),
        PropType::Int => Value::Int(values::parse_i32(text).ok()?),
        PropType::Bool => Value::Bool(values::parse_bool(text).ok()?),
        PropType::Reference => return None,
    })
}

/// The initial value of a bag property: the prefab element's attribute,
/// else the default.
fn bag_initial(world: &World, t: Target, bag: &Bag) -> Value {
    let attr = match t {
        Target::Item(e) => item_attr(world, e, bag.0),
        Target::Component(e, k) => component_attr(world, e, k, bag.0),
        _ => None,
    };
    attr.and_then(|a| parse_as(bag.1, &a))
        .unwrap_or_else(|| bag.2.value())
}

fn item_attr(world: &World, e: Entity, name: &str) -> Option<String> {
    let prefab = world.get::<ItemRef>(e)?.prefab;
    world
        .get_resource::<PrefabAttributes>()?
        .items
        .get(prefab)?
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.clone())
}

fn component_attr(world: &World, e: Entity, k: u16, name: &str) -> Option<String> {
    let prefab = world.get::<ItemRef>(e)?.prefab;
    world
        .get_resource::<PrefabAttributes>()?
        .components
        .get(prefab)?
        .get(k as usize)?
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.clone())
}

/// Root and component element attributes of every item prefab (bag
/// initial values).
#[derive(bevy_ecs::prelude::Resource, Debug, Default)]
pub struct PrefabAttributes {
    /// Root attributes by prefab.
    pub items: Vec<Vec<(String, String)>>,
    /// Component attributes by prefab and component.
    pub components: Vec<Vec<Vec<(String, String)>>>,
}

/// The parts of item component `k`.
fn parts(world: &World, e: Entity, k: u16) -> Vec<Part> {
    world
        .get::<ItemParts>(e)
        .map(|p| {
            p.slots
                .iter()
                .filter(|s| s.component == k as usize)
                .map(|s| s.part)
                .collect()
        })
        .unwrap_or_default()
}

fn device(world: &World, e: Entity, k: u16) -> Option<usize> {
    parts(world, e, k).into_iter().find_map(|p| match p {
        Part::Device(d) => Some(d),
        _ => None,
    })
}

fn logic(world: &World, e: Entity, k: u16) -> Option<usize> {
    parts(world, e, k).into_iter().find_map(|p| match p {
        Part::Logic(i) => Some(i),
        _ => None,
    })
}

fn has_part(world: &World, e: Entity, k: u16, part: Part) -> bool {
    parts(world, e, k).contains(&part)
}

fn char_id(world: &World, e: Entity) -> Option<crate::EntityId> {
    world.get::<Character>(e).map(|c| c.id)
}

/// Reads a property (`None` = the target has no such property).
pub(crate) fn read(world: &World, t: Target, name: &str) -> Option<Value> {
    read_typed(world, t, name).map(|(_, v)| v)
}

/// Reads a property with its type.
pub(crate) fn read_typed(world: &World, t: Target, name: &str) -> Option<(PropType, Value)> {
    if let Some(v) = read_modelled(world, t, name) {
        return Some(v);
    }
    if name == "obstructvision" && matches!(t, Target::Character(_)) {
        // The old name of "is vision obstructed at all".
        let (_, v) = read_typed(world, t, "obstructvisionamount")?;
        return Some((
            T::Bool,
            Value::Bool(matches!(v, Value::Float(a) if a > 0.01)),
        ));
    }
    if name == "hideface"
        && let Target::Character(e) = t
    {
        let hidden = crate::sim::presentation::face_hidden(world, e);
        return Some((T::Bool, Value::Bool(hidden)));
    }
    let bag = bag_of(world, t, name)?;
    let v = world
        .get_resource::<PropBags>()
        .and_then(|b| b.0.get(&(t, name.to_owned())).cloned())
        .unwrap_or_else(|| bag_initial(world, t, bag));
    Some((bag.1, v))
}

fn f(v: f32) -> Option<(PropType, Value)> {
    Some((PropType::Float, Value::Float(v)))
}

fn b(v: bool) -> Option<(PropType, Value)> {
    Some((PropType::Bool, Value::Bool(v)))
}

fn read_modelled(world: &World, t: Target, name: &str) -> Option<(PropType, Value)> {
    // Seen by no AI and no sonar (`ai-core.md` §4.5).
    if name == "indetectable" && t.is_entity() {
        let target = world.get::<crate::sim::ai::targets::AiTarget>(t.entity());
        return b(target.is_some_and(crate::sim::ai::targets::AiTarget::is_indetectable));
    }
    match t {
        Target::Item(e) => read_item(world, e, name),
        Target::Component(e, k) => read_component(world, e, k, name),
        Target::Character(e) => read_character(world, e, name),
        Target::Limb(e, k) => {
            let rd = world.get::<Ragdoll>(e)?;
            let l = rd.limbs.get(k as usize)?;
            match name {
                "issevered" => b(l.severed),
                "removed" => b(false),
                "scale" => f(l.scale),
                "hidden" => b(l.hidden),
                "mass" => f(l.mass),
                "blinktimer" => f(l.blink.timer),
                _ => None,
            }
        }
        Target::Hull(e) => {
            let h = world.get::<HullState>(e)?;
            let volume = h.volume();
            match name {
                "oxygen" => f(h.oxygen),
                "oxygenpercentage" => f(if volume > 0.0 {
                    h.oxygen / volume * 100.0
                } else {
                    0.0
                }),
                "watervolume" => f(h.water),
                "waterpercentage" => f(if volume > 0.0 {
                    h.water / volume * 100.0
                } else {
                    0.0
                }),
                "volume" => f(volume),
                _ => None,
            }
        }
        Target::Structure(_) => None,
    }
}

/// An effect has written this property, which nothing else keeps.
fn written(world: &World, t: Target, name: &str) -> bool {
    world
        .get_resource::<PropBags>()
        .is_some_and(|bags| bags.0.contains_key(&(t, name.to_owned())))
}

fn read_item(world: &World, e: Entity, name: &str) -> Option<(PropType, Value)> {
    let cond = world.get::<ItemCondition>(e).copied();
    match name {
        "condition" | "health" => f(cond?.value),
        "maxcondition" => f(cond?.max),
        "conditionpercentage" => f(cond?.ratio() * 100.0),
        "tags" => {
            let id = world.get::<GameId>(e)?.0;
            let tags = world
                .get_resource::<Placements>()
                .and_then(|p| p.0.get(&id))
                .map(|p| p.tags.join(","))
                .unwrap_or_default();
            Some((PropType::Text, Value::Text(tags)))
        }
        "scale" => {
            let id = world.get::<GameId>(e)?.0;
            f(world
                .get_resource::<Placements>()
                .and_then(|p| p.0.get(&id))
                .map_or(1.0, |p| p.scale))
        }
        "iscontained" | "parentinventory" => {
            let id = world.get::<GameId>(e)?.0;
            let store = world.get_resource::<Inventories>();
            let parent = store.and_then(|s| s.parent(id));
            if name == "iscontained" {
                return b(parent.is_some());
            }
            let v = match parent.and_then(|p| store?.get(p)) {
                None => Value::Null,
                Some(i) if i.owner_character().is_some() => {
                    Value::Text("Barotrauma.CharacterInventory".into())
                }
                Some(_) => Value::Text("Barotrauma.ItemInventory".into()),
            };
            Some((PropType::Reference, v))
        }
        "inwater" => b(super::triggers::item_in_water(world, e)),
        "hulloxygenpercentage" => {
            let h = target::item_hull(world, e).and_then(|h| world.get::<HullState>(h));
            f(h.map_or(0.0, |h| {
                let v = h.volume();
                if v > 0.0 { h.oxygen / v * 100.0 } else { 0.0 }
            }))
        }
        "inplayersubmarine" => b(world.get::<SubIndex>(e).is_some_and(|s| s.0 == 0)),
        "worldpositionx" => f(target::item_world_position(world, e)[0]),
        "sightrange" | "soundrange" => {
            let target = world.get::<crate::sim::ai::targets::AiTarget>(e);
            f(target.map_or(0.0, |t| {
                if name == "sightrange" {
                    t.sight
                } else {
                    t.sound
                }
            }))
        }
        "removed" => b(false),
        // What an effect has set comes first (read below).
        "quality" | "indestructible" if written(world, Target::Item(e), name) => None,
        "quality" => Some((
            PropType::Int,
            Value::Int(
                world
                    .get::<crate::sim::fabricators::run::ItemQuality>(e)
                    .map_or(0, |q| q.0),
            ),
        )),
        "speed" => {
            let id = world.get::<GameId>(e)?.0;
            f(world
                .get_resource::<crate::sim::Physics>()
                .and_then(|p| p.0.solver().body(p.0.body(id)?))
                .filter(|body| body.is_enabled())
                .map_or(0.0, |body| body.linear_velocity().length()))
        }
        "indestructible" => b(world
            .get::<ItemRef>(e)
            .and_then(|r| {
                world
                    .get_resource::<weapons::WeaponLibrary>()?
                    .facts
                    .get(r.prefab)
            })
            .is_some_and(|x| x.durability.indestructible)),
        "physicsbodyactive" => {
            let id = world.get::<GameId>(e)?.0;
            b(world
                .get_resource::<crate::sim::Physics>()
                .and_then(|p| p.0.body(id).map(|h| (p, h)))
                .is_some_and(|(p, h)| p.0.solver().body(h).is_some_and(|b| b.is_enabled())))
        }
        _ => None,
    }
}

/// The loudness of a rate (%): nothing below 1 % and while it is off.
fn rate_heard(on: bool, rate: f32) -> f32 {
    if on && rate >= 1.0 { rate / 100.0 } else { 0.0 }
}

fn read_component(world: &World, e: Entity, k: u16, name: &str) -> Option<(PropType, Value)> {
    if let Some(v) = crate::sim::gardening::read(world, e, usize::from(k), name) {
        return Some(v);
    }
    let comp = target::component_name(world, e, k)?.to_ascii_lowercase();
    if comp == "infestableventcomponent"
        && let Some(v) = crate::sim::misc_items::nest::read(world, e, name)
    {
        return match v {
            Ok(on) => b(on),
            Err(x) => f(x),
        };
    }
    if comp == "linedrawer"
        && let Some(on) = weapons::guide::shines(world, e, name)
    {
        return b(on);
    }
    if comp == "singularitycomponent"
        && let Some(v) = crate::sim::misc_items::singularity::read(world, e, name)
    {
        return match v {
            Ok(on) => b(on),
            Err(x) => f(x),
        };
    }
    if let Some(d) = device(world, e, k) {
        let net = world.get_resource::<PowerNet>()?;
        let dev = net.devices().get(d)?;
        match name {
            "voltage" => return f(net.voltage(dev)),
            "relativevoltage" => return f(crate::sim::audio::relative_voltage(net, dev)),
            "powerconsumption" => return f(dev.power_consumption),
            "currpowerconsumption" => return f(dev.curr_consumption),
            "minvoltage" => return f(dev.min_voltage()),
            "isactive" => return b(dev.is_active()),
            _ => {}
        }
        match &dev.role {
            Role::Battery(bat) => match name {
                "charge" => return f(bat.charge()),
                "chargepercentage" => {
                    let cap = bat.effective_capacity();
                    return f(if cap > 0.0 {
                        bat.charge() / cap * 100.0
                    } else {
                        0.0
                    });
                }
                "capacity" => return f(bat.effective_capacity()),
                "rechargespeed" => return f(bat.recharge_speed()),
                "maxrechargespeed" => return f(bat.max_recharge_speed()),
                // Without a recharge speed 0 ÷ 0: no comparison holds.
                "rechargeratio" => return f(bat.recharge_speed() / bat.max_recharge_speed()),
                "outputdisabled" => return b(bat.output_disabled),
                _ => {}
            },
            Role::Relay(_, r) if name == "ison" => return b(r.is_on),
            // `power.md` §7.6: the junction box's warning lights read it.
            role if name == "overload" && role.transfer().is_some() => {
                return b(role.transfer().is_some_and(|t| t.overload));
            }
            Role::Consumer(_) if name == "ison" && (comp == "lightcomponent" || comp == "pump") => {
                return b(dev.is_active());
            }
            _ => {}
        }
    }
    if name == "showmessage"
        && let Some(i) = logic(world, e, k)
        && let Logic::Terminal(t) = &world.get::<LogicParts>(e)?.0.get(i)?.kind
    {
        let last = t.history.last().map(|l| l.text.clone());
        return Some((PropType::Text, Value::Text(last.unwrap_or_default())));
    }
    if let Some(i) = logic(world, e, k)
        && name == "isactive"
    {
        let parts = world.get::<LogicParts>(e)?;
        return b(parts.0.get(i)?.active);
    }
    if has_part(world, e, k, Part::Pump)
        && let Some(p) = world.get::<PumpState>(e)
    {
        match name {
            "flowpercentage" => return f(p.flow_percentage),
            "maxflow" => return f(p.max_flow),
            "disabled" => return b(p.disabled),
            "currflow" => return f(p.current_flow),
            // `pumps-vents-oxygen.md` §3: a current hull whose water is
            // ≥ 1.05 × its volume (the weak points' activity conditional).
            "ishullfull" => {
                return b(p
                    .hull
                    .and_then(|h| world.get::<HullState>(h))
                    .is_some_and(|h| h.water >= 1.05 * h.volume()));
            }
            _ => {}
        }
    }
    if has_part(world, e, k, Part::Vent)
        && let Some(v) = world.get::<VentState>(e)
        && let Some(x) = match name {
            "oxygenflow" => Some(v.oxygen_flow),
            "oxygenflowblockedtime" => Some(v.blocked),
            _ => None,
        }
    {
        return f(x);
    }
    if has_part(world, e, k, Part::Door)
        && let Some(d) = world.get::<DoorState>(e)
    {
        match name {
            "isopen" | "shouldbeopen" => return b(d.open),
            "isjammed" => return b(d.jammed),
            "stuck" => return f(d.stuck),
            "isstuck" => return b(d.is_stuck),
            "openingspeed" => return f(d.opening_speed),
            "closingspeed" => return f(d.closing_speed),
            "openstate" => return f(d.amount),
            _ => {}
        }
    }
    if has_part(world, e, k, Part::Machine(DevicePart::Reactor))
        && let Some(r) = world.get::<ReactorState>(e)
    {
        match name {
            "temperature" => return f(r.temperature()),
            "temperaturecritical" => return b(r.temperature_critical()),
            "fissionrate" => return f(r.fission_rate()),
            "turbineoutput" => return f(r.turbine_output()),
            "availablefuel" => return f(r.available_fuel),
            "autotemp" => return b(r.auto_temp),
            "poweron" => return b(r.power_on),
            "targetfissionrate" => return f(r.target_fission_rate),
            "targetturbineoutput" => return f(r.target_turbine_output),
            "fuelconsumptionrate" => return f(r.fuel_consumption_rate()),
            _ => {}
        }
        if let Some(s) = &r.singular {
            match name {
                "feedingrate" => return f(r.fission_rate()),
                "containmentrate" => return f(r.containment()),
                "targetfeedingrate" => return f(r.target_fission_rate),
                "targetcontainmentrate" => return f(r.target_containment()),
                "singularitystrength" => return f(s.strength.unwrap_or(0.0)),
                // How loud the sounds of the two rates are.
                "feedingratesound" => return f(rate_heard(r.power_on, r.fission_rate())),
                "containmentratesound" => return f(rate_heard(r.power_on, r.containment())),
                "issingularityescaping" => return b(s.is_escaping()),
                "singularityunstable" => return b(s.unstable()),
                "incriticalcondition" => {
                    return b(crate::sim::machines::singular::is_critical(world, e));
                }
                _ => {}
            }
        }
    }
    if has_part(world, e, k, Part::Machine(DevicePart::Steering))
        && let Some(s) = world.get::<SteeringState>(e)
    {
        match name {
            "autopilot" => return b(s.autopilot()),
            "maintainpos" => return b(s.maintain_pos()),
            "levelstartselected" => return b(s.level_start_selected()),
            "levelendselected" => return b(s.level_end_selected()),
            _ => {}
        }
    }
    if has_part(world, e, k, Part::Machine(DevicePart::Sonar))
        && let Some(s) = world.get::<SonarState>(e)
    {
        match name {
            "zoom" => return f(s.zoom()),
            "currentmode" => {
                let m = SONAR_MODES[usize::from(!s.active)];
                return Some((PropType::Enum(SONAR_MODES), Value::Text(m.to_owned())));
            }
            "usedirectionalping" => return b(s.directional),
            _ => {}
        }
    }
    // `engine-steering.md` §4: the lit engine reads its own volume.
    if name == "currentvolume" && has_part(world, e, k, Part::Machine(DevicePart::Engine)) {
        return f(crate::sim::audio::component_number(
            world, e, k as usize, name,
        )?);
    }
    // `repair.md` §4.3: the stress warnings.
    if name == "stressdeteriorationmultiplier"
        && let Some(unit) = world
            .get::<crate::sim::repair::ItemRepair>(e)
            .and_then(|r| r.units.iter().find(|u| u.def.component == k as usize))
    {
        return f(unit.stress_multiplier);
    }
    // Client-side interface states (`tutorial-runtime.md` §3.3, §4.5).
    if name == "isinfographicvisible" && has_part(world, e, k, Part::Machine(DevicePart::Reactor)) {
        return b(world
            .get_resource::<super::ClientProps>()
            .is_some_and(|c| c.infographic_visible.contains(&e)));
    }
    if name == "selecteditemidentifier"
        && world
            .get::<crate::sim::fabricators::FabricatorState>(e)
            .is_some_and(|fab| fab.component == k as usize)
    {
        let v = world
            .get_resource::<super::ClientProps>()
            .and_then(|c| c.fabricator_selection.get(&e).cloned())
            .unwrap_or_default();
        return Some((PropType::Text, Value::Text(v)));
    }
    // `signal-components.md` §22: the water detector's in-water state.
    if name == "waterdetected"
        && let Some(parts) = world.get::<LogicParts>(e)
        && let Some(slot) = parts.0.iter().find(|s| s.component == k as usize)
        && let Logic::Water(w) = &slot.kind
    {
        return b(w.in_water);
    }
    // `signal-components.md` §21: a flak bolt bursts when its sensor has
    // detected something.
    if name == "motiondetected"
        && let Some(parts) = world.get::<LogicParts>(e)
        && let Some(slot) = parts.0.iter().find(|s| s.component == k as usize)
        && let Logic::Motion(m) = &slot.kind
    {
        return b(m.detected);
    }
    // `ropes.md` §14: the rope timers' conditionals read whether the
    // projectile is stuck.
    if name == "isstucktotarget"
        && let Some(st) = world
            .get::<weapons::Weapon>(e)
            .and_then(|w| w.projectile.as_ref())
        && world.get::<weapons::Weapon>(e).is_some_and(|w| {
            w.defs
                .defs
                .projectile
                .as_ref()
                .is_some_and(|p| p.component == k as usize)
        })
    {
        return b(st.stick.is_some());
    }
    if comp == "controller" && name == "state" {
        return b(crate::sim::interaction::controller::state(
            world,
            e,
            usize::from(k),
        ));
    }
    if name == "attached"
        && ATTACHABLE.contains(&comp.as_str())
        && !written(world, Target::Component(e, k), name)
    {
        return b(world
            .get::<crate::sim::interaction::ItemInteract>(e)
            .is_some_and(|i| i.attached));
    }
    if name == "triggeractive" && comp == "triggercomponent" {
        return b(crate::sim::misc_items::trigger::is_triggered(
            world,
            e,
            usize::from(k),
        ));
    }
    // `ropes.md` §2.4: `snapped` on a rope that exists.
    if name == "snapped"
        && let Some(r) = world.get::<crate::sim::ropes::Rope>(e)
        && r.component == k as usize
    {
        return b(r.snapped);
    }
    // `docking-port.md` §14: the lights' conditionals read `docked`.
    if has_part(world, e, k, Part::Docking)
        && let Some(d) = world.get::<crate::sim::docking::DockingPort>(e)
    {
        match name {
            "docked" => return b(d.docked),
            "maindockingport" => return b(d.def.main),
            "isactive" => return b(true),
            // `docking-port.md` §3: some port qualifies as adjacent.
            "anotherportinproximity" => {
                return b(crate::sim::docking::adjacent(world, e).is_some());
            }
            "atendexit" => return b(crate::sim::docking::at_end_exit(world, e)),
            _ => {}
        }
    }
    match name {
        "doesbleed" => b(crate::sim::occupant::does_bleed(world, e, usize::from(k))?),
        "isactive" => {
            let v = world
                .get_resource::<PropBags>()
                .and_then(|bags| bags.0.get(&(Target::Component(e, k), name.to_owned())))
                .and_then(|v| match v {
                    Value::Bool(b) => Some(*b),
                    _ => None,
                })
                .unwrap_or_else(|| {
                    component_attr(world, e, k, "isactive")
                        .is_some_and(|v| values::parse_serialized_bool(v.trim()))
                });
            b(v)
        }
        "ignoresignals" => b(world
            .get::<ItemParts>(e)
            .and_then(|p| p.slots.iter().find(|s| s.component == k as usize))
            .map_or_else(
                || {
                    component_attr(world, e, k, "ignoresignals")
                        .is_some_and(|v| values::parse_serialized_bool(&v))
                },
                |s| s.ignore_signals,
            )),
        // Visual properties of decorative-sprite conditionals
        // (`item-sprites.md` §4.4).
        _ => match crate::sim::item_view::visual_property(world, e, k as usize, name)? {
            crate::sim::item_view::VisualValue::Float(v) => f(v),
            crate::sim::item_view::VisualValue::Bool(v) => b(v),
        },
    }
}

fn read_character(world: &World, e: Entity, name: &str) -> Option<(PropType, Value)> {
    let ch = world.get::<Character>(e)?;
    let rd = world.get::<Ragdoll>(e);
    let h = world
        .get_resource::<Healths>()
        .and_then(|h| h.0.get(&ch.id));
    let reg = world
        .get_resource::<crate::sim::characters::health::AfflictionRegistry>()
        .map(|r| r.0.clone());
    let in_water = rd.is_some_and(|r| r.in_water);
    match name {
        "isdead" => b(!ch.alive),
        // A player controls it: player input, or the crew's controlled
        // character (pipe weak point triggers, `misc-item-components.md`
        // §4.1).
        "isplayer" => b(ch.input.is_some()
            || world
                .get_resource::<crate::sim::crew::CrewState>()
                .is_some_and(|s| s.controlled.is_some() && s.controlled == Some(ch.id))),
        "inwater" => b(in_water),
        "lockhands" => b(rd?.hands_locked()),
        "disablerunning" => b(rd?.anim.no_running > 0.0),
        // The whole ragdoll (`ropes.md` §3.4): spears drag only on light
        // targets.
        "mass" => f(rd?.mass),
        "stun" => f(ch.stun_value()),
        "ishuman" => b(ch.species.eq_ignore_ascii_case("human")),
        "ispet" => b(crate::sim::talents::is_pet(world, e)),
        "isbot" => b(crate::sim::events::world::is_bot(world, e)),
        "islocalplayer" => b(crate::sim::events::world::is_player(world, e)),
        "teamid" => {
            use abyssal_content::jobs::Team;
            let name = match crate::sim::info::team_of(world, e) {
                Team::None => "None",
                Team::Team1 => "Team1",
                Team::Team2 => "Team2",
                Team::FriendlyNpc => "FriendlyNPC",
            };
            Some((PropType::Enum(TEAMS), Value::Text(name.to_owned())))
        }
        // The speed of the collider, whatever moves it.
        "currentspeed" => f(rd.and_then(Ragdoll::collider).map_or(0.0, |c| {
            world
                .get_resource::<crate::sim::Physics>()
                .map_or(0.0, |p| {
                    crate::sim::characters::ragdoll::velocity(p.0.solver(), c.body).length()
                })
        })),
        // Creatures without the enemy AI are idle.
        "aistate" => {
            let state = world
                .get::<crate::sim::ai::enemy::Creature>(e)
                .map_or("Idle", |c| c.state.name());
            Some((PropType::Enum(AI_STATES), Value::Text(state.to_owned())))
        }
        "islatched" => b(world
            .get::<crate::sim::ai::enemy::Creature>(e)
            .is_some_and(|c| c.latched)),
        "ishusk" => b(world
            .get::<crate::sim::ai::enemy::Creature>(e)
            .is_some_and(|c| c.husk)),
        "wasfullhealth" => b(h?.was_in_full_health),
        "jobidentifier" => {
            let job = world
                .get::<crate::sim::info::Info>(e)
                .and_then(|i| Some(i.0.job.as_ref()?.identifier().to_owned()));
            Some((PropType::Text, Value::Text(job.unwrap_or_default())))
        }
        "isincapacitated" => b(ch.incapacitated || !ch.alive),
        "speciesname" => Some((PropType::Text, Value::Text(ch.species.clone()))),
        "speedmultiplier" => f(world.get::<SpeedStack>(e).map_or(1.0, |s| s.current)),
        "removed" => b(ch.removed),
        "isunconscious" => b(h.zip(reg.as_deref()).is_some_and(|(h, r)| h.unconscious(r))),
        "health" => f(h?.vitality),
        "maxhealth" | "maxvitality" => f(h?.max_vitality),
        "healthpercentage" => {
            let h = h?;
            f(if h.max_vitality > 0.0 {
                h.vitality / h.max_vitality * 100.0
            } else {
                0.0
            })
        }
        "oxygen" => f(h?.oxygen(in_water)),
        "oxygenavailable" => f(h?.oxygen_available),
        "usehulloxygen" => b(h?.use_hull_oxygen),
        "pressureprotection" => f(h?.pressure_protection),
        "healthmultiplier" => f(h?.health_multiplier),
        "needsair" => b(h?.needs_air),
        "needswater" => b(h?.needs_water),
        "needsoxygen" => b(h?.needs_oxygen(in_water)),
        "unkillable" => b(h?.unkillable),
        "godmode" => b(h?.god_mode),
        "ismachine" => b(h?.is_machine),
        "hulloxygenpercentage" => {
            let hull = rd
                .and_then(|r| r.hull)
                .and_then(|h| world.get::<HullState>(h));
            f(hull.map_or(0.0, |h| {
                let v = h.volume();
                if v > 0.0 { h.oxygen / v * 100.0 } else { 0.0 }
            }))
        }
        "inplayersubmarine" => b(rd.and_then(|r| r.sub) == Some(0)),
        // Job tests (`tutorial-runtime.md` §3.3): the job identifier of the
        // character's info; `IsMedic` matches any job whose identifier
        // contains `medicaldoctor`. No info or no job → false.
        "isassistant" | "iscaptain" | "isengineer" | "ismechanic" | "issecurity" | "ismedic" => {
            let job = world.get::<crate::sim::info::Info>(e).and_then(|i| {
                i.0.job
                    .as_ref()
                    .map(|j| j.identifier().to_ascii_lowercase())
            });
            let Some(job) = job else {
                return b(false);
            };
            b(match name {
                "isassistant" => job == "assistant",
                "iscaptain" => job == "captain",
                "isengineer" => job == "engineer",
                "ismechanic" => job == "mechanic",
                // Matches original behaviour: the three security jobs
                // (`ai-human.md` §6.9).
                "issecurity" => matches!(
                    job.as_str(),
                    "securityofficer" | "vipsecurityofficer" | "outpostsecurityofficer"
                ),
                _ => job.contains("medicaldoctor"),
            })
        }
        // The animation controller's state (`conditionals.md` §4.2 step 4,
        // `animation.md` §3.2).
        "anim" => {
            use crate::sim::characters::anim::AnimState as A;
            let state = rd.map_or(A::None, |r| r.anim.state);
            let i = match state {
                A::None => 0,
                A::Climbing => 1,
                A::UsingItem => 2,
                A::Struggle => 3,
                A::Cpr => 4,
                A::UsingItemWhileClimbing => 5,
            };
            Some((PropType::Enum(ANIMS), Value::Text(ANIMS[i].to_owned())))
        }
        _ => None,
    }
}

/// `Anim` member names in declaration order (`animation.md` §3.2).
const ANIMS: &[&str] = &[
    "None",
    "Climbing",
    "UsingItem",
    "Struggle",
    "CPR",
    "UsingItemWhileClimbing",
];

/// `AIState` member names (`ai-enemy.md` §4).
const AI_STATES: &[&str] = &[
    "Idle",
    "Attack",
    "Escape",
    "Eat",
    "Flee",
    "Avoid",
    "Aggressive",
    "PassiveAggressive",
    "Protect",
    "Observe",
    "Freeze",
    "Follow",
    "GoTo",
    "FleeTo",
    "Patrol",
    "PlayDead",
    "HideTo",
    "Hiding",
];

/// Components that hang on walls.
const ATTACHABLE: &[&str] = &[
    "holdable",
    "meleeweapon",
    "rangedweapon",
    "repairtool",
    "throwable",
];

/// Sonar `CurrentMode` member names (`sonar.md` §2: active / passive).
const SONAR_MODES: &[&str] = &["Active", "Passive"];

/// What a write did that the caller must follow up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteOutcome {
    /// Nothing more.
    Done,
    /// The item's condition crossed 0 (power flags, OnBroken).
    ConditionCrossed,
}

/// Writes a typed value through the property's setter.
pub(crate) fn write(
    world: &mut World,
    t: Target,
    name: &str,
    v: Value,
) -> Result<WriteOutcome, String> {
    match write_modelled(world, t, name, &v) {
        Some(r) => r,
        None => {
            if bag_of(world, t, name).is_some() {
                // The old name sets the amount to a half or to nothing, and
                // the amount stays within 0-1 (`world-rendering.md` §5.2).
                let (name, v) = match (name, v) {
                    ("obstructvision", Value::Bool(on)) if matches!(t, Target::Character(_)) => (
                        "obstructvisionamount",
                        Value::Float(if on { 0.5 } else { 0.0 }),
                    ),
                    ("obstructvisionamount", Value::Float(a)) => {
                        (name, Value::Float(a.clamp(0.0, 1.0)))
                    }
                    (_, v) => (name, v),
                };
                if let Some(mut bags) = world.get_resource_mut::<PropBags>() {
                    bags.0.insert((t, name.to_owned()), v);
                }
                Ok(WriteOutcome::Done)
            } else {
                Err(format!("property \"{name}\" cannot be written"))
            }
        }
    }
}

fn want_f32(v: &Value) -> Result<f32, String> {
    v.as_f32().ok_or_else(|| "expected a number".to_owned())
}

fn want_bool(v: &Value) -> Result<bool, String> {
    match v {
        Value::Bool(b) => Ok(*b),
        _ => Err("expected a bool".to_owned()),
    }
}

fn bool_text(b: bool) -> &'static str {
    if b { "true" } else { "false" }
}

type WriteResult = Option<Result<WriteOutcome, String>>;

fn done(r: Result<(), String>) -> WriteResult {
    Some(r.map(|()| WriteOutcome::Done))
}

fn write_modelled(world: &mut World, t: Target, name: &str, v: &Value) -> WriteResult {
    if name == "indetectable" && t.is_entity() {
        return done(want_bool(v).map(|on| {
            let target = world.get_mut::<crate::sim::ai::targets::AiTarget>(t.entity());
            if let Some(mut target) = target {
                target.set_indetectable(on);
            }
        }));
    }
    match t {
        Target::Item(e) => write_item(world, e, name, v),
        Target::Component(e, k) => write_component(world, e, k, name, v),
        Target::Character(e) => write_character(world, e, name, v),
        Target::Hull(e) => {
            if name != "oxygen" {
                return None;
            }
            let x = match want_f32(v) {
                Ok(x) => x,
                Err(m) => return Some(Err(m)),
            };
            let mut h = world.get_mut::<HullState>(e)?;
            let volume = h.volume();
            h.oxygen = x.clamp(0.0, volume.max(0.0));
            done(Ok(()))
        }
        Target::Limb(..) | Target::Structure(_) => None,
    }
}

fn write_item(world: &mut World, e: Entity, name: &str, v: &Value) -> WriteResult {
    match name {
        "condition" => {
            let x = match want_f32(v) {
                Ok(x) => x,
                Err(m) => return Some(Err(m)),
            };
            let id = world.get::<GameId>(e)?.0;
            // The condition setter (`repair.md` §1.2 step 4): a welded
            // door's weld absorbs the drop first (`repair-tool.md` §17
            // item 15: cutting a welded door loses weld from both effects).
            let current = world.get::<ItemCondition>(e)?.value;
            let x = match world.get_mut::<DoorState>(e) {
                Some(mut door) => match door.absorb_damage(current, x) {
                    Some(v) => v,
                    None => return done(Ok(())),
                },
                None => x,
            };
            let mut c = world.get_mut::<ItemCondition>(e)?;
            let crossed = c.set(x);
            let now = c.value;
            if crossed {
                if let Some(mut net) = world.get_resource_mut::<PowerNet>() {
                    net.condition_changed(id, now);
                }
                return Some(Ok(WriteOutcome::ConditionCrossed));
            }
            done(Ok(()))
        }
        // The item's AI target (`ai-core.md` §4.7.3); items without one
        // ignore it.
        "sightrange" | "soundrange" => {
            let x = match want_f32(v) {
                Ok(x) => x.max(0.0),
                Err(m) => return Some(Err(m)),
            };
            crate::sim::ai::targets::ensure_item(world, e);
            if let Some(mut t) = world.get_mut::<crate::sim::ai::targets::AiTarget>(e) {
                if name == "sightrange" {
                    t.set_sight(x);
                } else {
                    t.set_sound(x);
                }
            }
            done(Ok(()))
        }
        "tags" => {
            let Value::Text(text) = v else {
                return Some(Err("expected a string".into()));
            };
            let id = world.get::<GameId>(e)?.0;
            let prefab_tags = prefab_tags(world, e);
            let mut placements = world.get_resource_mut::<Placements>()?;
            let p = placements.0.get_mut(&id)?;
            let mut tags = prefab_tags;
            for t in values::identifier_list(text) {
                if !tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                    tags.push(t.to_owned());
                }
            }
            p.tags = tags;
            done(Ok(()))
        }
        "scale" => {
            let x = match want_f32(v) {
                Ok(x) => x,
                Err(m) => return Some(Err(m)),
            };
            let id = world.get::<GameId>(e)?.0;
            let mut placements = world.get_resource_mut::<Placements>()?;
            placements.0.get_mut(&id)?.scale = x;
            done(Ok(()))
        }
        _ => None,
    }
}

/// An item prefab's tags.
pub(crate) fn prefab_tags(world: &World, e: Entity) -> Vec<String> {
    world
        .get::<ItemRef>(e)
        .and_then(|r| {
            world
                .get_resource::<crate::sim::inventory::InventoryDefs>()?
                .0
                .get(r.prefab)
                .map(|d| d.tags.clone())
        })
        .unwrap_or_default()
}

fn write_component(world: &mut World, e: Entity, k: u16, name: &str, v: &Value) -> WriteResult {
    let comp = target::component_name(world, e, k)?.to_ascii_lowercase();
    if let Some(r) = crate::sim::gardening::write(world, e, usize::from(k), name, v) {
        return done(r);
    }
    if comp == "infestableventcomponent" && name == "infestationprogress" {
        return done(want_f32(v).map(|x| crate::sim::misc_items::nest::set_progress(world, e, x)));
    }
    if comp == "singularitycomponent" && name == "strength" {
        let set = |x| crate::sim::misc_items::singularity::set_strength(world, e, x);
        return done(want_f32(v).map(set));
    }
    if comp == "vent" && name == "oxygenflowblockedtime" {
        let mut vent = world.get_mut::<VentState>(e)?;
        return done(want_f32(v).map(|x| vent.blocked = x));
    }
    if comp == "linedrawer" && matches!(name, "ison" | "isactive") {
        return done(want_bool(v).map(|on| weapons::guide::switch(world, e, on)));
    }
    if let Some(d) = device(world, e, k) {
        let text = match v {
            Value::Float(x) => x.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Bool(b) => bool_text(*b).to_owned(),
            _ => String::new(),
        };
        let mut net = world.get_resource_mut::<PowerNet>()?;
        let dev = net.devices_mut().get_mut(d)?;
        let known = matches!(
            name,
            "voltage" | "powerconsumption" | "currpowerconsumption" | "minvoltage" | "isactive"
        ) || matches!(
            (&dev.role, name),
            (
                Role::Battery(_),
                "charge" | "capacity" | "rechargespeed" | "maxrechargespeed"
            ) | (Role::Relay(..), "ison")
        ) || (name == "ison" && (comp == "lightcomponent" || comp == "pump"));
        if known {
            dev.apply_attribute(name, &text);
            return done(Ok(()));
        }
    }
    if name == "showmessage"
        && let Value::Text(text) = v
        && let Some(i) = logic(world, e, k)
    {
        let mut parts = world.get_mut::<LogicParts>(e)?;
        if let Logic::Terminal(t) = &mut parts.0.get_mut(i)?.kind {
            t.show(text);
            return done(Ok(()));
        }
    }
    if let Some(i) = logic(world, e, k)
        && name == "isactive"
    {
        let on = match want_bool(v) {
            Ok(b) => b,
            Err(m) => return Some(Err(m)),
        };
        let mut parts = world.get_mut::<LogicParts>(e)?;
        parts.0.get_mut(i)?.active = on;
        return done(Ok(()));
    }
    if has_part(world, e, k, Part::Pump) {
        let mut p = world.get_mut::<PumpState>(e)?;
        match name {
            "flowpercentage" => {
                return done(want_f32(v).map(|x| p.set_flow(x)));
            }
            "maxflow" => return done(want_f32(v).map(|x| p.max_flow = x)),
            "disabled" => return done(want_bool(v).map(|x| p.disabled = x)),
            _ => {}
        }
    }
    if has_part(world, e, k, Part::Door) {
        // `doors.md` §2.2: asks the door to move, as a click does.
        if name == "shouldbeopen" {
            return done(want_bool(v).map(|x| {
                if world.get::<DoorState>(e).is_some_and(|d| d.open != x) {
                    crate::sim::interaction::act::door_toggle(world, e, None, false);
                }
            }));
        }
        let mut d = world.get_mut::<DoorState>(e)?;
        match name {
            // At once, without movement or sound.
            "isopen" => return done(want_bool(v).map(|x| d.set_is_open(x))),
            "isjammed" => return done(want_bool(v).map(|x| d.jammed = x)),
            "stuck" => return done(want_f32(v).map(|x| d.set_stuck(x))),
            "openingspeed" => return done(want_f32(v).map(|x| d.opening_speed = x)),
            "closingspeed" => return done(want_f32(v).map(|x| d.closing_speed = x)),
            _ => {}
        }
    }
    if has_part(world, e, k, Part::Machine(DevicePart::Reactor)) {
        let mut r = world.get_mut::<ReactorState>(e)?;
        let text = match v {
            Value::Float(x) => x.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Bool(b) => bool_text(*b).to_owned(),
            _ => String::new(),
        };
        if matches!(
            name,
            "temperature"
                | "fissionrate"
                | "turbineoutput"
                | "availablefuel"
                | "autotemp"
                | "poweron"
                | "targetfissionrate"
                | "targetturbineoutput"
                | "fuelconsumptionrate"
                | "feedingrate"
                | "containmentrate"
                | "targetfeedingrate"
                | "targetcontainmentrate"
        ) {
            r.apply_attribute(name, &text);
            return done(Ok(()));
        }
    }
    if has_part(world, e, k, Part::Machine(DevicePart::Steering)) {
        let mut s = world.get_mut::<SteeringState>(e)?;
        match name {
            "autopilot" => return done(want_bool(v).map(|x| s.set_autopilot(x))),
            // Unticking the selected destination does nothing
            // (`engine-steering.md` §7.4).
            "maintainpos" | "levelstartselected" | "levelendselected" => {
                let d = match name {
                    "maintainpos" => crate::sim::Destination::Maintain,
                    "levelstartselected" => crate::sim::Destination::LevelStart,
                    _ => crate::sim::Destination::LevelEnd,
                };
                return done(want_bool(v).map(|x| {
                    if x {
                        s.select(d);
                    }
                }));
            }
            _ => {}
        }
    }
    // `ropes.md` §7.1: writing `snapped` goes through the flag setter.
    if name == "snapped"
        && world
            .get::<crate::sim::ropes::Rope>(e)
            .is_some_and(|r| r.component == k as usize)
    {
        let on = match want_bool(v) {
            Ok(b) => b,
            Err(m) => return Some(Err(m)),
        };
        crate::sim::ropes::set_snapped(world, e, on);
        return done(Ok(()));
    }
    if has_part(world, e, k, Part::Machine(DevicePart::Sonar)) {
        match name {
            "zoom" => {
                let mut s = world.get_mut::<SonarState>(e)?;
                return done(want_f32(v).map(|x| s.set_zoom(x)));
            }
            "currentmode" => {
                let Value::Text(m) = v else {
                    return Some(Err("expected a sonar mode".into()));
                };
                let mut s = world.get_mut::<SonarState>(e)?;
                s.active = m.eq_ignore_ascii_case("Active");
                return done(Ok(()));
            }
            "usedirectionalping" => {
                let mut s = world.get_mut::<SonarState>(e)?;
                return done(want_bool(v).map(|x| s.directional = x));
            }
            _ => {}
        }
    }
    match name {
        "isactive" => {
            let on = match want_bool(v) {
                Ok(b) => b,
                Err(m) => return Some(Err(m)),
            };
            let mut bags = world.get_resource_mut::<PropBags>()?;
            bags.0
                .insert((Target::Component(e, k), name.to_owned()), Value::Bool(on));
            done(Ok(()))
        }
        "ignoresignals" => {
            let on = match want_bool(v) {
                Ok(b) => b,
                Err(m) => return Some(Err(m)),
            };
            let mut parts = world.get_mut::<ItemParts>(e)?;
            for s in parts.slots.iter_mut().filter(|s| s.component == k as usize) {
                s.ignore_signals = on;
            }
            done(Ok(()))
        }
        _ => None,
    }
}

fn write_character(world: &mut World, e: Entity, name: &str, v: &Value) -> WriteResult {
    let id = char_id(world, e)?;
    match name {
        // `animation.md` §4.1: lasts 0.1 s after the last write.
        "disablerunning" => done(want_bool(v).map(|on| {
            if on && let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
                rd.anim.no_running = 0.1;
            }
        })),
        // `cpr-and-dragging.md` §2.6.
        "lockhands" => {
            let lock = match want_bool(v) {
                Ok(x) => x,
                Err(m) => return Some(Err(m)),
            };
            world.get_mut::<Ragdoll>(e)?.write_lock_hands(lock);
            if lock {
                crate::sim::characters::drag::clear(world, e);
            }
            done(Ok(()))
        }
        "speedmultiplier" => {
            let x = match want_f32(v) {
                Ok(x) => x,
                Err(m) => return Some(Err(m)),
            };
            let mut ent = world.get_entity_mut(e).ok()?;
            if let Some(mut s) = ent.get_mut::<SpeedStack>() {
                s.push(x);
            } else {
                let mut s = SpeedStack::default();
                s.push(x);
                ent.insert(s);
            }
            done(Ok(()))
        }
        "healthmultiplier" | "oxygenavailable" | "usehulloxygen" | "unkillable" | "needsair" => {
            let mut healths = world.get_resource_mut::<Healths>()?;
            let h = healths.0.get_mut(&id)?;
            done(match name {
                "healthmultiplier" => want_f32(v).map(|x| h.stack_health_multiplier(x)),
                "oxygenavailable" => want_f32(v).map(|x| h.oxygen_available = x),
                "usehulloxygen" => want_bool(v).map(|x| h.use_hull_oxygen = x),
                "unkillable" => want_bool(v).map(|x| h.unkillable = x),
                _ => want_bool(v).map(|x| h.needs_air = x),
            })
        }
        "pressureprotection" => {
            let x = match want_f32(v) {
                Ok(x) => x,
                Err(m) => return Some(Err(m)),
            };
            let time = (world
                .get_resource::<crate::sim::TickCount>()
                .map_or(0, |t| t.0)) as f64
                * crate::sim::clock::STEP;
            let mut healths = world.get_resource_mut::<Healths>()?;
            healths.0.get_mut(&id)?.set_pressure_protection(x, time);
            done(Ok(()))
        }
        "oxygen" => {
            let x = match want_f32(v) {
                Ok(x) => x,
                Err(m) => return Some(Err(m)),
            };
            crate::sim::characters::health::with_healths(world, &[e], |hc, _, rd, _, _| {
                hc.health.set_oxygen(hc.reg, x, rd.in_water);
            });
            done(Ok(()))
        }
        "isdead" => {
            let dead = match want_bool(v) {
                Ok(b) => b,
                Err(m) => return Some(Err(m)),
            };
            if dead {
                crate::sim::characters::health::with_healths(world, &[e], |hc, _, _, _, _| {
                    let cause = CauseOfDeath {
                        kind: CauseOfDeathType::Unknown,
                        affliction: None,
                        killer: None,
                    };
                    hc.health.kill(hc.reg, cause, hc.out);
                });
            }
            done(Ok(()))
        }
        _ => None,
    }
}
