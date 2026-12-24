// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the resources of an outpost are made of and what makes them change:
//! definitions only. How they behave is `abyssal-world`'s `home_harbor`.
//! Rules: `docs/specs/home-harbor/02-resources.md`.

use abyssal_xml::Element;

use super::items::ItemRules;
use super::{list, text};
use crate::prefabs::attrs::{bool_or, f32_or, i32_or, vec2_or};
use crate::status_effects::conditional::{CompareOp, LogicOp};

/// A number, or the amount of a resource.
#[derive(Debug, Clone, PartialEq)]
pub enum Operand {
    /// A number.
    Number(f32),
    /// The amount of this resource.
    Resource(String),
}

/// What a condition looks at.
#[derive(Debug, Clone, PartialEq)]
pub enum Subject {
    /// A resource, against a number or another resource.
    Amount {
        /// The resource.
        resource: String,
        /// What it is compared with.
        with: Operand,
    },
    /// A status indicator is on (or, with `NotEquals`, off).
    Indicator(String),
}

/// A `Conditional` of a resource.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    /// What it looks at.
    pub subject: Subject,
    /// The comparison.
    pub op: CompareOp,
    /// The resource is that of a mission's destination.
    pub of_destination: bool,
    /// It is compared with one of the destination.
    pub with_destination: bool,
}

impl Condition {
    pub(super) fn read(el: &Element) -> Result<Self, String> {
        let indicator = text(el, "hasresourcestatusindicator");
        let (subject, op) = if indicator.is_empty() {
            let (resource, condition) = (text(el, "resource"), text(el, "condition"));
            if resource.is_empty() || condition.is_empty() {
                return Err("a condition needs a resource and a comparison".to_owned());
            }
            let (op, value) = CompareOp::split(&condition);
            let with = value.trim().parse().map_or_else(
                |_| Operand::Resource(value.trim().to_owned()),
                Operand::Number,
            );
            (Subject::Amount { resource, with }, op)
        } else {
            let (op, name) = CompareOp::split(&indicator);
            if name.trim().is_empty() || !matches!(op, CompareOp::Equals | CompareOp::NotEquals) {
                return Err(format!("\"{indicator}\" is no status indicator"));
            }
            (Subject::Indicator(name.trim().to_owned()), op)
        };
        Ok(Self {
            subject,
            op,
            of_destination: bool_or(el, "comparefromdestinationoutpost", false),
            with_destination: bool_or(el, "comparetodestinationoutpost", false),
        })
    }
}

/// Conditions and how they combine. None: they hold.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Conditions {
    /// All, or one of them.
    pub op: LogicOp,
    /// The conditions.
    pub list: Vec<Condition>,
}

impl Conditions {
    fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        Self::read_named(el, "conditional", errors)
    }

    pub(super) fn read_named(el: &Element, name: &str, errors: &mut Vec<String>) -> Self {
        let mut list = Vec::new();
        for e in el.children.iter().filter(|e| e.is(name)) {
            match Condition::read(e) {
                Ok(c) => list.push(c),
                Err(e) => errors.push(e),
            }
        }
        let op = if text(el, "conditionalcomparison").eq_ignore_ascii_case("or") {
            LogicOp::Or
        } else {
            LogicOp::And
        };
        Self { op, list }
    }
}

/// A step of a [`Change`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    /// Becomes the operand.
    Set,
    /// Plus.
    Add,
    /// Minus.
    Subtract,
    /// Times.
    Multiply,
    /// Divided by.
    Divide,
    /// The smaller of both.
    Min,
    /// The larger of both.
    Max,
}

impl Operator {
    /// By its name, letter case ignored.
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "set" => Self::Set,
            "add" => Self::Add,
            "subtract" => Self::Subtract,
            "multiply" => Self::Multiply,
            "divide" => Self::Divide,
            "min" => Self::Min,
            "max" => Self::Max,
            _ => return None,
        })
    }

    /// The name in a save.
    pub fn name(self) -> &'static str {
        match self {
            Self::Set => "Set",
            Self::Add => "Add",
            Self::Subtract => "Subtract",
            Self::Multiply => "Multiply",
            Self::Divide => "Divide",
            Self::Min => "Min",
            Self::Max => "Max",
        }
    }

    /// `a` changed by `b`.
    pub fn apply(self, a: f32, b: f32) -> f32 {
        match self {
            Self::Set => b,
            Self::Add => a + b,
            Self::Subtract => a - b,
            Self::Multiply => a * b,
            Self::Divide => a / b,
            Self::Min => a.min(b),
            Self::Max => a.max(b),
        }
    }
}

/// How the log explains a [`Change`] without a text of its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Source {
    /// It happens by itself.
    #[default]
    Natural,
    /// The resource has reached a soft limit.
    SoftCap,
    /// Another resource causes it.
    Related,
}

/// A change of a resource (`Generation`, or a `Setter` of a calculated one).
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// Every how many world steps; 0 or less: every one.
    pub interval: i32,
    /// Chance to happen, 0–1.
    pub probability: f32,
    /// What the log says.
    pub source: Source,
    /// The resource the log names as the cause.
    pub related: String,
    /// The log's text; empty: by [`Change::source`].
    pub log_text: String,
    /// The change goes to this resource too, times the number.
    pub add_to: (String, f32),
    /// The change is taken from this resource, times the number.
    pub take_from: (String, f32),
    /// Not at these location types.
    pub not_at: Vec<String>,
    /// Logged in an outpost of the player, and in others.
    pub logged: [bool; 2],
    /// The steps, applied one after the other.
    pub steps: Vec<(Operator, Operand)>,
    /// When it happens.
    pub conditions: Conditions,
}

impl Change {
    fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let mut steps = Vec::new();
        for e in el.children.iter().filter(|e| !e.is("conditional")) {
            let Some(op) = Operator::parse(&e.name) else {
                errors.push(format!("unknown operator <{}>", e.name));
                continue;
            };
            let resource = text(e, "resource");
            let operand = if resource.is_empty() {
                Operand::Number(f32_or(e, "constant", 0.0))
            } else {
                Operand::Resource(resource)
            };
            steps.push((op, operand));
        }
        let shared = |name: &str| {
            let ratio = format!("{name}ratio");
            (text(el, name), f32_or(el, &ratio, 1.0))
        };
        let source = text(el, "source").to_ascii_lowercase();
        Self {
            interval: i32_or(el, "interval", 1),
            probability: f32_or(el, "probability", 1.0),
            source: match source.as_str() {
                "softcap" => Source::SoftCap,
                "relatedresource" => Source::Related,
                _ => Source::Natural,
            },
            related: text(el, "relatedresource"),
            log_text: text(el, "logtexttag"),
            add_to: shared("addtootherresource"),
            take_from: shared("takefromotherresource"),
            not_at: list(el, "disabledonlocationtypes"),
            logged: ["logplayerowned", "lognpcoutpost"].map(|a| bool_or(el, a, true)),
            steps,
            conditions: Conditions::read(el, errors),
        }
    }
}

/// Prices of some items while a [`Indicator`] is on.
#[derive(Debug, Clone, PartialEq)]
pub struct PriceChange {
    /// Items with one of these tags.
    pub tags: Vec<String>,
    /// Times this.
    pub multiplier: f32,
    /// The store has as many as it can.
    pub plenty: bool,
}

impl PriceChange {
    /// Whether it is about an item with these tags.
    pub fn concerns(&self, tags: &[String]) -> bool {
        let named = |t: &String| tags.iter().any(|x| x.eq_ignore_ascii_case(t));
        self.tags.iter().any(named)
    }
}

/// Something an outpost is known for, such as a lack of food
/// (`ResourceStatusIndicator`).
#[derive(Debug, Clone, PartialEq)]
pub struct Indicator {
    /// `identifier`.
    pub identifier: String,
    /// `name`; empty: the text `ResourceStatusIndicator.<identifier>`.
    pub name: String,
    /// `description`, likewise with `.description`.
    pub description: String,
    /// Not shown.
    pub hidden: bool,
    /// Only at these location types (none: at all).
    pub location_types: Vec<String>,
    /// When it is on.
    pub conditions: Conditions,
    /// Prices while it is on.
    pub prices: Vec<PriceChange>,
    /// `Icon`, a sprite with a `color` (red).
    pub icon: Option<Element>,
}

impl Indicator {
    fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let identifier = text(el, "identifier");
        if identifier.is_empty() {
            errors.push("a status indicator without an identifier".to_owned());
        }
        for e in &el.children {
            if !["conditional", "pricemultiplier", "icon"]
                .iter()
                .any(|n| e.is(n))
            {
                errors.push(format!("status indicator \"{identifier}\": <{}>?", e.name));
            }
        }
        let prices = el.children.iter().filter(|e| e.is("pricemultiplier"));
        Self {
            name: text(el, "name"),
            description: text(el, "description"),
            hidden: bool_or(el, "hidden", false),
            location_types: list(el, "locationtypes"),
            conditions: Conditions::read(el, errors),
            prices: prices
                .map(|e| PriceChange {
                    tags: list(e, "itemtags"),
                    multiplier: f32_or(e, "multiplier", 1.0),
                    plenty: bool_or(e, "increaseavailability", false),
                })
                .collect(),
            icon: el.child("icon").cloned(),
            identifier,
        }
    }
}

/// A mission that a resource sends out.
#[derive(Debug, Clone, PartialEq)]
pub struct MissionTrigger {
    /// The mission, or else a tag; `[faction]` is the outpost's faction.
    pub mission: String,
    /// See [`MissionTrigger::mission`].
    pub tag: String,
    /// Chance per world step, 0–1.
    pub probability: f32,
    /// Only from outposts of these factions (none: of all).
    pub factions: Vec<String>,
    /// Only from outposts that belonged to these before.
    pub previous_factions: Vec<String>,
    /// How far the destination may be; 0: the outpost itself.
    pub distance: i32,
    /// The destination has the same faction.
    pub same_faction: bool,
    /// It had the same faction before.
    pub same_faction_before: bool,
    /// It has another faction.
    pub other_faction: bool,
    /// It has none.
    pub no_faction: bool,
    /// It is an enemy.
    pub hostile: bool,
    /// It is the player's.
    pub player_owned: bool,
    /// Neither end is hostile to the player.
    pub peaceful: bool,
    /// The player is on the way there.
    pub entering: bool,
    /// It may be a gate between biomes.
    pub gates: bool,
    /// Not with a mission of these types on the first stretch of the way.
    pub not_beside: Vec<String>,
    /// As hard as the hardest level visited so far.
    pub hardest_so_far: bool,
    /// The place becomes known on the map.
    pub discover: bool,
    /// When it may be sent.
    pub conditions: Vec<Condition>,
    /// What it changes here: the resource (empty: this one) and how.
    pub here: Vec<(String, Change)>,
    /// What it changes at the destination.
    pub there: Vec<(String, Change)>,
}

impl MissionTrigger {
    pub(super) fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let flag = |name, default| bool_or(el, name, default);
        let (mission, tag) = (text(el, "missionidentifier"), text(el, "missiontag"));
        if mission.is_empty() && tag.is_empty() {
            errors.push("a mission trigger without a mission".to_owned());
        }
        let (mut here, mut there) = (Vec::new(), Vec::new());
        for e in el.children.iter().filter(|e| e.is("generation")) {
            let change = (text(e, "resource"), Change::read(e, errors));
            if text(e, "target").eq_ignore_ascii_case("destination") {
                there.push(change);
            } else {
                here.push(change);
            }
        }
        Self {
            mission,
            tag,
            probability: f32_or(el, "probability", 1.0),
            factions: list(el, "allowedfactions"),
            previous_factions: list(el, "allowedpreviousfactions"),
            distance: i32_or(el, "maxdistancefromdestinationoutpost", 1),
            same_faction: flag("requiresamefactiondestinationoutpost", false),
            same_faction_before: flag("requirepreviouslysamefactiondestinationoutpost", false),
            other_faction: flag("requiredifferentfactiondestinationoutpost", false),
            no_faction: flag("requirenofactiondestinationoutpost", false),
            hostile: flag("requirehostiledestinationoutpost", false),
            player_owned: flag("requiredestinationplayeroutpost", false),
            peaceful: flag("requirenonhostiletoplayer", false),
            entering: flag("requireenteringlocation", false),
            gates: flag("allowbiomegatedestination", true),
            not_beside: list(el, "disallowifmissionsoftypeinpath"),
            hardest_so_far: flag("difficultybasedonfurthestexploredlevel", false),
            discover: flag("marklocationasdiscovered", false),
            conditions: Conditions::read(el, errors).list,
            here,
            there,
        }
    }
}

/// An event that a resource starts when the player comes to the outpost.
#[derive(Debug, Clone, PartialEq)]
pub struct EventTrigger {
    /// The event, or else a tag.
    pub event: String,
    /// See [`EventTrigger::event`].
    pub tag: String,
    /// Chance, 0–1.
    pub probability: f32,
    /// Only at outposts of these factions (none: of all).
    pub factions: Vec<String>,
    /// Only at these location types (none: at all).
    pub location_types: Vec<String>,
    /// When it starts.
    pub conditions: Vec<Condition>,
}

impl EventTrigger {
    fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let (event, tag) = (text(el, "eventidentifier"), text(el, "eventtag"));
        if event.is_empty() && tag.is_empty() {
            errors.push("an event trigger without an event".to_owned());
        }
        Self {
            event,
            tag,
            probability: f32_or(el, "probability", 1.0),
            factions: list(el, "allowedfactions"),
            location_types: list(el, "allowedlocationtypes"),
            conditions: Conditions::read(el, errors).list,
        }
    }
}

/// The numbers around a resource that an outpost's kind can change.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// Amount of a new outpost: whole numbers from the first to below the
    /// second.
    pub default: [f32; 2],
    /// Least amount.
    pub min: f32,
    /// Largest amount.
    pub max: f32,
    /// Counts while the true amount is unknown; below 0: none.
    pub simulated: f32,
    /// Always this amount; below 0: not so.
    pub fixed: f32,
    /// The resource whose change the log shows instead.
    pub log_as: String,
    /// Items per unit (item resources).
    pub item_ratio: f32,
    /// Used-up items stay, empty (item resources).
    pub deplete: bool,
    /// They are emptied little by little (item resources).
    pub deplete_gradually: bool,
}

/// A different value of a resource at some outposts (`Override`).
#[derive(Debug, Clone, PartialEq)]
pub struct Exception {
    /// At this location type; empty: any.
    pub location_type: String,
    /// Not at this one.
    pub not_at: String,
    /// Of this faction; empty: any.
    pub faction: String,
    /// The attributes that differ.
    values: Element,
}

impl Exception {
    fn applies(&self, location_type: &str, faction: Option<&str>) -> bool {
        let is = |want: &str, have: &str| want.is_empty() || want.eq_ignore_ascii_case(have);
        is(&self.location_type, location_type)
            && is(&self.faction, faction.unwrap_or(""))
            && (self.not_at.is_empty() || !self.not_at.eq_ignore_ascii_case(location_type))
    }
}

/// A part of a [`Kind::Combined`] resource.
#[derive(Debug, Clone, PartialEq)]
pub struct Share {
    /// The resource.
    pub resource: String,
    /// Its share of a change.
    pub ratio: f32,
    /// It takes part when the sum grows.
    pub grows: bool,
    /// Only at this location type; empty: at all.
    pub location_type: String,
}

/// Where the amount of a resource comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// A number of its own.
    Simple,
    /// Calculated anew from its setters.
    Variable(Vec<Change>),
    /// Something the campaign counts: `CurrentPopulation` and the like.
    Linked(String),
    /// The sum of others.
    Combined {
        /// The others.
        parts: Vec<Share>,
        /// A decrease empties them one after the other.
        in_order: bool,
    },
    /// Devices of the outpost: tags and how much each counts.
    Facility(Vec<(String, f32)>),
    /// Missions with this tag on offer.
    Missions(String),
    /// Inhabitants by job and skill.
    People {
        /// Jobs that count.
        jobs: Vec<String>,
        /// How much each counts.
        per_job: f32,
        /// A skill that counts; empty: none.
        skill: String,
        /// From this level on.
        from_level: f32,
        /// How much at that level and at 100.
        per_skill: [f32; 2],
    },
    /// Share of rooms with enough light, in percent.
    Lighting,
    /// Rooms with certain furniture.
    Furnished {
        /// All of these; named twice: two of them.
        needs: Vec<String>,
        /// None of these.
        without: Vec<String>,
        /// Of these together a number in [`Kind::Furnished::range`].
        counted: Vec<String>,
        /// Least and most.
        range: [i32; 2],
    },
    /// Items in the outpost.
    Items(ItemRules),
    /// Goes to the active technology; never an amount.
    ResearchPoints,
}

impl Kind {
    fn read(el: &Element, errors: &mut Vec<String>) -> Option<Self> {
        let children = |name: &'static str| el.children.iter().filter(move |e| e.is(name));
        Some(match el.name.to_ascii_lowercase().as_str() {
            "simpleresource" => Self::Simple,
            "variableresource" => {
                let setters: Vec<Change> = children("setter")
                    .map(|e| Change::read(e, errors))
                    .collect();
                if setters.is_empty() {
                    errors.push("a calculated resource without setters is always 0".to_owned());
                }
                Self::Variable(setters)
            }
            "linkedresource" => {
                let source = text(el, "source");
                let path = source.split_once("::").map_or("", |(_, path)| path);
                Self::Linked(path.to_owned())
            }
            "combinedresource" => Self::Combined {
                parts: children("resource")
                    .map(|e| Share {
                        resource: text(e, "identifier"),
                        ratio: f32_or(e, "ratio", 1.0),
                        grows: bool_or(e, "allowincrement", true),
                        location_type: text(e, "locationtype"),
                    })
                    .filter(|p| !p.resource.is_empty())
                    .collect(),
                in_order: bool_or(el, "decreasesequentially", false),
            },
            "facilityresource" => {
                let own = text(el, "facilitytag");
                let own = (!own.is_empty()).then(|| {
                    let each = f32_or(el, "itemstovaluemultiplier", 1.0);
                    (own, each)
                });
                let others = children("item").map(|e| {
                    let each = i32_or(e, "ratio", 1) as f32;
                    (text(e, "tag"), each)
                });
                Self::Facility(
                    own.into_iter()
                        .chain(others.filter(|t| !t.0.is_empty()))
                        .collect(),
                )
            }
            "missionresource" => Self::Missions(text(el, "missiontag")),
            "npcresource" => Self::People {
                jobs: list(el, "acceptedjobs"),
                per_job: f32_or(el, "amountaddedbyjob", 1.0),
                skill: text(el, "relevantskill"),
                from_level: f32_or(el, "minskillamount", 0.0),
                per_skill: ["amountaddedbyskillmin", "amountaddedbyskillmax"]
                    .map(|a| f32_or(el, a, 0.0)),
            },
            "lightingresource" => Self::Lighting,
            "furnishedhullresource" => Self::Furnished {
                needs: list(el, "requireditems"),
                without: list(el, "excludeditems"),
                counted: list(el, "countitems"),
                range: [i32_or(el, "mincount", 0), i32_or(el, "maxcount", i32::MAX)],
            },
            "itemresource" => Self::Items(ItemRules::read(el, errors)),
            "researchpointresource" => Self::ResearchPoints,
            _ => {
                errors.push(format!("unknown kind of resource <{}>", el.name));
                return None;
            }
        })
    }

    /// Nobody can set the amount of this kind.
    pub fn is_derived(&self) -> bool {
        !matches!(
            self,
            Self::Simple
                | Self::Linked(_)
                | Self::Combined { .. }
                | Self::Items(_)
                | Self::ResearchPoints
        )
    }
}

/// How a resource behaves.
#[derive(Debug, Clone, PartialEq)]
pub struct Behavior {
    /// Where its amount comes from.
    pub kind: Kind,
    /// What changes it every world step.
    pub changes: Vec<Change>,
    /// What the outpost becomes known for.
    pub indicators: Vec<Indicator>,
    /// Missions it sends.
    pub missions: Vec<MissionTrigger>,
    /// Events it starts.
    pub events: Vec<EventTrigger>,
    limits: Limits,
    exceptions: Vec<Exception>,
}

impl Behavior {
    /// Reads a definition; `None` for an unknown kind.
    pub fn read(el: &Element, errors: &mut Vec<String>) -> Option<Self> {
        let kind = Kind::read(el, errors)?;
        let mut exceptions = Vec::new();
        for e in el.children.iter().filter(|e| e.is("override")) {
            const PLACE: [&str; 3] = ["locationtype", "excludedlocationtype", "faction"];
            let [location_type, not_at, faction] = PLACE.map(|a| text(e, a));
            let named = |a: &str| PLACE.iter().any(|p| p.eq_ignore_ascii_case(a));
            let nowhere = [&location_type, &not_at, &faction]
                .iter()
                .all(|p| p.is_empty());
            if nowhere || e.attributes.iter().all(|(a, _)| named(a)) {
                errors.push("an override needs a place and a value".to_owned());
                continue;
            }
            exceptions.push(Exception {
                location_type,
                not_at,
                faction,
                values: e.clone(),
            });
        }
        fn each<T>(
            el: &Element,
            name: &str,
            errors: &mut Vec<String>,
            read: fn(&Element, &mut Vec<String>) -> T,
        ) -> Vec<T> {
            let found = el.children.iter().filter(|e| e.is(name));
            found.map(|e| read(e, errors)).collect()
        }
        Some(Self {
            kind,
            changes: each(el, "generation", errors, Change::read),
            indicators: each(el, "resourcestatusindicator", errors, Indicator::read),
            missions: each(el, "missiontrigger", errors, MissionTrigger::read),
            events: each(el, "eventtrigger", errors, EventTrigger::read),
            limits: limits(el, &Limits::default()),
            exceptions,
        })
    }

    /// The numbers at an outpost, and whether an exception hides or shows
    /// the resource there. Later exceptions win.
    pub fn at(&self, location_type: &str, faction: Option<&str>) -> (Limits, Option<bool>) {
        let mut out = self.limits.clone();
        let mut hidden = None;
        for e in &self.exceptions {
            if e.applies(location_type, faction) {
                out = limits(&e.values, &out);
                if e.values.attr("hidden").is_some() {
                    hidden = Some(bool_or(&e.values, "hidden", false));
                }
            }
        }
        (out, hidden)
    }

    /// The numbers before any exception.
    pub fn limits(&self) -> &Limits {
        &self.limits
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            default: [0.0; 2],
            min: 0.0,
            max: f32::MAX,
            simulated: -1.0,
            fixed: -1.0,
            log_as: String::new(),
            item_ratio: 1.0,
            deplete: false,
            deplete_gradually: false,
        }
    }
}

/// The numbers an element gives, the rest as in `base`.
fn limits(el: &Element, base: &Limits) -> Limits {
    let log_as = el.attr("logasresource").map(|v| v.trim().to_owned());
    Limits {
        default: vec2_or(el, "defaultamount", base.default),
        min: f32_or(el, "minamount", base.min),
        max: f32_or(el, "maxamount", base.max),
        simulated: f32_or(el, "simulatedvalue", base.simulated),
        fixed: f32_or(el, "staticamount", base.fixed),
        log_as: log_as.unwrap_or_else(|| base.log_as.clone()),
        item_ratio: f32_or(el, "itemratio", base.item_ratio),
        deplete: bool_or(el, "depleteitemsinsteadofremoving", base.deplete),
        deplete_gradually: bool_or(el, "depleteitemsgradually", base.deplete_gradually),
    }
}
