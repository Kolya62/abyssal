// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The parts of items that make resources: workstations, machines that run
//! by themselves, plants, troughs of farm animals.
//! Rules: `docs/specs/home-harbor/04-makers.md` §1.

use abyssal_xml::Element;

use super::animals::Animals;
use super::generators::{GeneratorDef, Origin};
use super::text;
use crate::prefabs::ItemPrefab;
use crate::prefabs::attrs::{bool_or, f32_or, i32_or, str_or};
use crate::status_effects::conditional::{CompareOp, Comparison, parse_conditional};

/// An item somebody should have, in a certain condition (percent).
#[derive(Debug, Clone, PartialEq)]
pub struct Wish {
    /// Identifier or tag.
    pub item: String,
    /// How whole it must be.
    pub condition: Option<(CompareOp, f32)>,
}

impl Wish {
    /// `name`, or `name operator number`.
    fn read(entry: &str, errors: &mut Vec<String>) -> Option<Self> {
        let Some((item, rest)) = entry.trim().split_once(' ') else {
            return Some(Self {
                item: entry.trim().to_owned(),
                condition: None,
            });
        };
        let (op, value) = CompareOp::split(rest.trim());
        match value.trim().parse() {
            Ok(value) if op != CompareOp::Equals => Some(Self {
                item: item.to_owned(),
                condition: Some((op, value)),
            }),
            _ => {
                errors.push(format!("workstation: \"{entry}\"?"));
                None
            }
        }
    }

    /// Whether an item of that condition will do.
    pub fn is_met(&self, percent: f32) -> bool {
        self.condition.is_none_or(|(op, n)| op.numbers(percent, n))
    }
}

/// A workstation: where inhabitants are put to work, and what they do there.
#[derive(Debug, Clone, PartialEq)]
pub struct Station {
    /// What who works there is called (text or key).
    pub title: String,
    /// The job they do meanwhile; empty: their own.
    pub job: String,
    /// How many can work there.
    pub places: i32,
    /// Order in windows, the highest first.
    pub menu_order: i32,
    /// Its colour in windows.
    pub color: [u8; 4],
    /// Priority of the work.
    pub priority: f32,
    /// The skill that counts and grows; empty: none.
    pub skill: String,
    /// How it grows in a world step.
    pub skill_gain: f32,
    /// Machines that stay clean while somebody works there.
    pub machines: i32,
    /// Without these in the outpost nothing is made.
    pub needs: Vec<String>,
    /// Brought to the station.
    pub brings: Vec<String>,
    /// Worn or held; without them there is no work.
    pub wears: Vec<String>,
    /// Worn or held if there are any.
    pub wears_if_any: Vec<String>,
    /// Carried; without them there is no work.
    pub carries: Vec<Wish>,
    /// Carried if there are any.
    pub carries_if_any: Vec<Wish>,
    /// Put away.
    pub drops: Vec<Wish>,
    /// Said when something to wear or to carry is nowhere.
    pub nothing_to_wear: String,
    /// See [`Station::nothing_to_wear`].
    pub nothing_to_carry: String,
    /// Other items to work on, and which of their components.
    pub operates: (Vec<String>, Vec<String>),
    /// Orders that belong to the work.
    pub orders: Vec<String>,
    /// Seconds between two times they are given; 0: whenever they are done.
    pub orders_every: f32,
    /// Only to somebody who has nothing else to do.
    pub orders_when_idle: bool,
    /// The work leads outside.
    pub outside: bool,
    /// Never farther from it than this; 0: anywhere in the room.
    pub desk: f32,
    /// The window that talking to them opens.
    pub window: String,
    /// The identifiers of the store they keep, its own first.
    pub store: Vec<String>,
    /// The event that talking to them is, and the tag of who speaks there.
    pub talk: Option<(String, String)>,
}

fn names(el: &Element, name: &str) -> Vec<String> {
    let parts = str_or(el, name).split([',', ';']);
    let parts = parts.map(str::trim).filter(|x| !x.is_empty());
    parts.map(str::to_owned).collect()
}

impl Station {
    fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let mut wishes = |name: &str| -> Vec<Wish> {
            let all = names(el, name);
            all.iter().filter_map(|x| Wish::read(x, errors)).collect()
        };
        let (carries, carries_if_any, drops) = (
            wishes("itemstocarry"),
            wishes("itemstocarryoptional"),
            wishes("itemstodrop"),
        );
        let talk = text(el, "conversationeventidentifier");
        Self {
            title: text(el, "jobtitle"),
            job: text(el, "overridingjobidentifier"),
            places: i32_or(el, "maxassignednpcs", 1),
            menu_order: i32_or(el, "menuorder", 1),
            color: el.attr("indicatorcolor").map_or(
                [128, 128, 128, 255],
                abyssal_xml::color::parse_color_or_white,
            ),
            priority: f32_or(el, "objectivepriority", 10.0),
            skill: text(el, "skillidentifier"),
            skill_gain: f32_or(el, "skillincreaseperworldstep", 0.0),
            machines: i32_or(el, "machinesmaintained", 0),
            needs: names(el, "itemsrequiredforresourcegeneration"),
            brings: names(el, "itemstotransporttoworkstation"),
            wears: names(el, "itemstoequip"),
            wears_if_any: names(el, "itemstoequipoptional"),
            carries,
            carries_if_any,
            drops,
            nothing_to_wear: text(el, "cantfinditemstoequipidentifier"),
            nothing_to_carry: text(el, "cantfinditemstocarryidentifier"),
            operates: (
                names(el, "itemstooperate"),
                names(el, "itemcomponentstooperate"),
            ),
            orders: names(el, "orderstoassign"),
            orders_every: f32_or(el, "orderreassignmentinterval", 0.0),
            orders_when_idle: bool_or(el, "ordersrequireidle", false),
            outside: bool_or(el, "allowoperateoutside", false),
            desk: f32_or(el, "deskjobwanderdistance", 0.0),
            window: text(el, "campaigninteractiontype"),
            store: names(el, "storeidentifier"),
            talk: (!talk.is_empty()).then(|| (talk, text(el, "conversationspeakertag"))),
        }
    }
}

/// What decides whether a maker works.
#[derive(Debug, Clone, PartialEq)]
pub enum Work {
    /// The state of the item, looked at every so many seconds.
    Machine(Vec<Comparison>, f32),
    /// A plant that somebody tends.
    Plant {
        /// The workstation of who tends it (identifier or tag); empty:
        /// nobody needs to.
        tended_by: String,
        /// How fast it grows while nobody is there.
        away: f32,
        /// What it bears, by weight.
        bears: Vec<(String, f32)>,
    },
    /// Farm animals in the room.
    Animals(Box<Animals>),
    /// Inhabitants.
    Station(Box<Station>),
}

/// A part of an item that makes resources.
#[derive(Debug, Clone, PartialEq)]
pub struct MakerDef {
    /// Where it stands.
    pub origin: Origin,
    /// Its place among the item's components.
    pub component: usize,
    /// Its `ResourceGenerator` as written.
    pub element: Option<Element>,
    /// What it makes.
    pub generator: GeneratorDef,
    /// Its own text for the log.
    pub log_text: String,
    /// Windows show something when there is one with this name.
    pub shown_on: String,
    /// The resource it is shown with.
    pub shown_with: String,
    /// What makes it work.
    pub work: Work,
}

/// The kinds of parts, as elements are called.
const KINDS: [&str; 4] = [
    "ConditionalResourceGeneratorComponent",
    "GrowableResourceGeneratorComponent",
    "CreatureResourceGeneratorComponent",
    "WorkstationComponent",
];

impl MakerDef {
    /// The parts of an item, in component order.
    pub fn of_item(prefab: &ItemPrefab, errors: &mut Vec<String>) -> Vec<Self> {
        let mut out: Vec<Self> = Vec::new();
        for (component, c) in prefab.components.iter().enumerate() {
            let Some(kind) = KINDS.iter().find(|k| k.eq_ignore_ascii_case(&c.name)) else {
                continue;
            };
            let el = &c.element;
            let same = |d: &&Self| d.origin.component == *kind;
            let origin = Origin {
                item: prefab.identifier.clone(),
                component: (*kind).to_owned(),
                index: out.iter().filter(same).count() as i32,
            };
            let element = el.child("resourcegenerator").cloned();
            let mut found = Vec::new();
            let work = match *kind {
                "ConditionalResourceGeneratorComponent" => {
                    let conditions = el.children_named("conditional");
                    let conditions = conditions.flat_map(|e| parse_conditional(e, &mut found));
                    Work::Machine(conditions.collect(), f32_or(el, "checkinterval", 1.0))
                }
                "GrowableResourceGeneratorComponent" => {
                    let plant = prefab.components.iter().map(|c| &c.element);
                    let plant = { plant }.find(|e| e.is("growable"));
                    let fruit = plant
                        .into_iter()
                        .flat_map(|e| e.children_named("produceditem"));
                    Work::Plant {
                        tended_by: text(el, "requiredworkstation"),
                        away: f32_or(el, "awaygrowthratemultiplier", 0.8),
                        // Matches original behaviour: the weight is an old
                        // attribute that plants no longer have.
                        bears: fruit
                            .map(|e| (text(e, "identifier"), f32_or(e, "probability", 0.0)))
                            .collect(),
                    }
                }
                "CreatureResourceGeneratorComponent" => {
                    Work::Animals(Box::new(Animals::read(el, &mut found)))
                }
                _ => Work::Station(Box::new(Station::read(el, &mut found))),
            };
            let empty = Element::default();
            let generator = GeneratorDef::read(element.as_ref().unwrap_or(&empty), &mut found);
            errors.extend(
                found
                    .into_iter()
                    .map(|e| format!("item \"{}\": {e}", prefab.identifier)),
            );
            out.push(Self {
                origin,
                component,
                element,
                generator,
                log_text: text(el, "logtexttag"),
                shown_on: text(el, "showoninterfaceidentifier"),
                shown_with: text(el, "resourceuiidentifier"),
                work,
            });
        }
        out
    }

    /// The workstation, if it is one.
    pub fn station(&self) -> Option<&Station> {
        match &self.work {
            Work::Station(s) => Some(s),
            _ => None,
        }
    }
}
