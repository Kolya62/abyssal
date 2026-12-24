// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Modules ordered for the player's outpost, and those to be taken down.
//! Both happen when the outpost is loaded the next time.
//!
//! Rules: `docs/specs/home-harbor/05-building.md` §1.

use std::collections::BTreeMap;

use abyssal_content::home_harbor::HomeHarbor;
use abyssal_content::home_harbor::modules::{Module, ModulePlan, Side};
use abyssal_content::outposts::modules::{Sides, SubFile};
use abyssal_core::collections::{HashMap, HashSet};
use abyssal_sim::outpost::PlacedModuleInfo;
use abyssal_sim::outpost::extend::{Addition, Changes};
use abyssal_sim::{EntityId, EntityKind, Rect};
use abyssal_xml::format::float_s;
use abyssal_xml::{RawElement, values};

use super::Outpost;
use crate::map::{Location, MapContent};
use crate::round::{RoundContent, RoundView};

/// The element of an ordered module, and the attribute of those to go.
pub(crate) const ELEMENT: &str = "PendingOutpostModule";
const REMOVALS: &str = "pendingModuleRemovals";
/// Matches original behaviour: a hallway is never longer.
pub const LONGEST_HALLWAY: f32 = 2500.0;
/// Matches original behaviour: so many modules an outpost can have.
pub const MOST_MODULES: usize = 30;

/// A module that has been paid for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Order {
    /// The gap of the outpost it joins: its id in the round, or between
    /// rounds in the saved outpost.
    pub gap: i64,
    /// The module.
    pub module: String,
    /// Which of its openings joins there.
    pub opening: i32,
    /// Length of the hallway; below 0 towards the left or down.
    pub hallway: f32,
    /// World steps until it can stand.
    pub steps: i32,
    /// The things it was built of.
    pub taken: Vec<String>,
}

impl Order {
    fn read(el: &RawElement) -> Self {
        let text = |name: &str| el.attr(name).unwrap_or("").trim().to_owned();
        let int = |name: &str| values::parse_i32(&text(name));
        let hallway: f32 = text("hallwaylength").parse().unwrap_or(0.0);
        let taken = text("itemstakentobuild");
        let taken = taken.split(',').map(str::trim).filter(|x| !x.is_empty());
        Self {
            gap: i64::from(int("gapid").unwrap_or(0)),
            module: text("moduleprefab"),
            opening: int("thisgapindex").unwrap_or(-1),
            hallway: hallway.clamp(-LONGEST_HALLWAY, LONGEST_HALLWAY),
            steps: int("timestepsremainingtobuild").unwrap_or(0),
            taken: taken.map(str::to_owned).collect(),
        }
    }

    fn write(&self) -> RawElement {
        let mut el = RawElement::new(ELEMENT);
        for (name, value) in [
            ("GapId", self.gap.to_string()),
            ("ModulePrefab", self.module.clone()),
            ("ThisGapIndex", self.opening.to_string()),
            ("HallwayLength", float_s(self.hallway)),
            ("TimeStepsRemainingToBuild", self.steps.to_string()),
            ("ItemsTakenToBuild", self.taken.join(",")),
        ] {
            el.set_attr(name, value);
        }
        el
    }
}

/// What is ordered for an outpost.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Orders {
    /// Modules to come.
    pub modules: Vec<Order>,
    /// Indices of modules to go.
    pub removals: Vec<i32>,
    /// Devices of the round and what they are exchanged for. The saved
    /// outpost has them already.
    pub exchanges: Vec<(EntityId, String)>,
    /// How far modules (by index) are to be moved, likewise.
    pub moves: BTreeMap<usize, [f32; 2]>,
}

impl Orders {
    /// From the location's element and the modules cut out of it.
    pub(crate) fn read(el: &RawElement, modules: &[RawElement]) -> Self {
        let removals = el.attr(REMOVALS).unwrap_or("").split(',');
        Self {
            modules: modules.iter().map(Order::read).collect(),
            removals: removals.filter_map(|x| x.trim().parse().ok()).collect(),
            exchanges: Vec::new(),
            moves: BTreeMap::new(),
        }
    }

    pub(crate) fn write(&self) -> Vec<RawElement> {
        self.modules.iter().map(Order::write).collect()
    }

    /// The attribute of what is to go.
    pub(crate) fn removals_text(&self) -> (&'static str, String) {
        let all: Vec<String> = self.removals.iter().map(i32::to_string).collect();
        (REMOVALS, all.join(","))
    }

    /// A world step of building.
    pub(super) fn step(&mut self) {
        for m in &mut self.modules {
            m.steps = (m.steps - 1).max(0);
        }
    }

    /// Whether a module is to go.
    pub fn goes(&self, index: usize) -> bool {
        self.removals
            .iter()
            .any(|i| usize::try_from(*i) == Ok(index))
    }

    /// How far a module is moved.
    pub fn moved(&self, index: usize) -> [f32; 2] {
        self.moves.get(&index).copied().unwrap_or_default()
    }

    /// What a device is exchanged for.
    pub fn exchange(&self, id: EntityId) -> Option<&str> {
        let found = self.exchanges.iter().find(|(i, _)| *i == id);
        found.map(|(_, new)| new.as_str())
    }

    /// Something changes when the outpost is loaded the next time;
    /// `elapsed`: world steps the round has lasted.
    pub fn ready(&self, elapsed: i32) -> bool {
        !self.removals.is_empty()
            || !self.exchanges.is_empty()
            || self.modules.iter().any(|m| m.steps <= elapsed)
    }
}

/// The module file of a definition.
pub fn file_of<'a>(content: &'a RoundContent, m: &Module) -> Option<(usize, &'a SubFile)> {
    let stem = stem(&m.file);
    let mut files = content.outposts.modules.iter().enumerate();
    files.find(|(_, f)| f.stem.eq_ignore_ascii_case(stem))
}

/// The definition of a module that stands somewhere, by the name of its
/// file.
pub fn definition<'a>(content: &'a RoundContent, file: &str) -> Option<&'a Module> {
    let mut files = content.outposts.modules.iter();
    let own = &files.find(|f| f.name.eq_ignore_ascii_case(file))?.stem;
    let mut all = content.map.home_harbor.modules.iter();
    all.find(|m| stem(&m.file).eq_ignore_ascii_case(own))
}

/// The name of a file without its folders and its ending.
fn stem(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

/// The side as the generator of outposts calls it.
pub fn sides(side: Side) -> Sides {
    match side {
        Side::Left => Sides::LEFT,
        Side::Right => Sides::RIGHT,
        Side::Top => Sides::TOP,
        Side::Bottom => Sides::BOTTOM,
    }
}

/// What the generator has to do when the outpost is loaded.
pub(crate) fn changes(content: &RoundContent, outpost: &Outpost) -> Changes {
    let data = &content.map.home_harbor;
    let mut out = Changes {
        gaps: outpost.orders.modules.iter().map(|m| m.gap).collect(),
        removals: { outpost.orders.removals.iter() }
            .filter_map(|&i| usize::try_from(i).ok())
            .collect(),
        nothing_above: { data.modules.iter().filter(|m| m.nothing_above) }
            .filter_map(|m| Some(file_of(content, m)?.0))
            .collect(),
        ..Changes::default()
    };
    for order in outpost.orders.modules.iter().filter(|m| m.steps <= 0) {
        let named = |m: &&Module| m.identifier.eq_ignore_ascii_case(&order.module);
        let found = { data.modules.iter() }.find(named).and_then(|m| {
            let (module, file) = file_of(content, m)?;
            let plan = ModulePlan::read(&file.root())?;
            let opening = *plan.openings.get(usize::try_from(order.opening).ok()?)?;
            let [x, y, w, h] = opening.rect;
            Some(Addition {
                gap: order.gap,
                module,
                category: m.category.clone(),
                opening: (Rect { x, y, w, h }, sides(opening.side)),
                hallway: order.hallway,
                nothing_above: m.nothing_above,
            })
        });
        match found {
            Some(a) => out.additions.push(a),
            None => tracing::error!("cannot build the module \"{}\"", order.module),
        }
    }
    out
}

/// The outpost has been loaded with its changes.
pub(crate) fn done(outpost: &mut Outpost, gaps: &[(i64, EntityId)]) {
    outpost.orders.modules.retain(|m| m.steps > 0);
    outpost.orders.removals.clear();
    outpost.orders.exchanges.clear();
    outpost.orders.moves.clear();
    for m in &mut outpost.orders.modules {
        if let Some((_, id)) = gaps.iter().find(|(g, _)| *g == m.gap) {
            m.gap = i64::from(id.0);
        }
    }
}

/// A place where a module can be joined.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// The gap.
    pub gap: EntityId,
    /// The module it belongs to (its index).
    pub module: usize,
    /// The side it is on.
    pub side: Sides,
    /// Its rect in the outpost.
    pub rect: Rect,
}

/// Where modules can be joined to the outpost of the round. What is ordered
/// for a place already is no matter here.
pub fn openings(round: &RoundView<'_>) -> Vec<Place> {
    let Some(outpost) = round.level.start_outpost_record() else {
        return Vec::new();
    };
    let Some(record) = round.records.submarines.get(outpost.submarine) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // One look at the entities instead of one for every gap.
    let mut entities = HashMap::default();
    let mut doors = HashMap::default();
    for e in &record.entities {
        entities.entry(e.id).or_insert(e);
        if matches!(e.kind, EntityKind::Item(_)) {
            for l in &e.links {
                doors.entry(*l).or_insert(e);
            }
        }
    }
    let ends = outpost
        .modules
        .iter()
        .flat_map(|o| [o.this_gap, o.previous_gap]);
    let joined: HashSet<EntityId> = ends.flatten().collect();
    for m in &outpost.modules {
        // As the module's file has it: rooms of the module on one side only.
        let of = |id: EntityId| entities.get(&id).copied();
        let k = outpost.modules.iter().position(|o| o.index == m.index);
        let rooms: Vec<Rect> = { k.and_then(|k| outpost.record_entities.get(k)).into_iter() }
            .flatten()
            .filter_map(|id| of(*id))
            .filter(|e| matches!(e.kind, EntityKind::Hull(_)))
            .map(|e| e.rect)
            .collect();
        for (gap, _) in &m.gaps {
            let Some(e) = of(*gap).filter(|_| !joined.contains(gap)) else {
                continue;
            };
            let door = doors.get(gap);
            // Matches original behaviour: only where the outpost ends with a
            // closed door; doors that are merely stuck lead nowhere for good.
            if !e.disabled && !door.is_some_and(|d| d.disabled) {
                continue;
            }
            if let EntityKind::Gap(g) = &e.kind
                && let Some(side) = edge(&e.rect, g.horizontal, &rooms)
            {
                out.push(Place {
                    gap: *gap,
                    module: m.index,
                    side,
                    rect: e.rect,
                });
            }
        }
    }
    out
}

/// Whether a gap has a door.
pub fn has_door(round: &RoundView<'_>, gap: EntityId) -> bool {
    let sub = round.level.start_outpost_record().map(|o| o.submarine);
    let record = sub.and_then(|s| round.records.submarines.get(s));
    record.is_some_and(|r| {
        let mut all = r.entities.iter();
        all.any(|e| e.links.contains(&gap) && matches!(e.kind, EntityKind::Item(_)))
    })
}

/// The second faction a finished module of the outpost brings.
pub(crate) fn brought_faction(data: &HomeHarbor, orders: &Orders) -> Option<String> {
    let ready = orders.modules.iter().filter(|m| m.steps <= 0);
    let modules = ready.filter_map(|o| {
        let mut all = data.modules.iter();
        all.find(|m| m.identifier.eq_ignore_ascii_case(&o.module))
    });
    let mut brought = modules
        .map(|m| &m.secondary_faction)
        .filter(|f| !f.is_empty());
    brought.next_back().cloned()
}

/// The second faction of the outpost the round is at after everything that
/// was ordered; `None` when nothing changes it.
pub(crate) fn second_faction(
    content: &RoundContent,
    orders: &Orders,
    standing: &[PlacedModuleInfo],
) -> Option<Option<String>> {
    let mut new = brought_faction(&content.map.home_harbor, orders);
    let mut leaves = false;
    if !orders.removals.is_empty() {
        for m in standing {
            let of = definition(content, &m.file).map(|d| &d.secondary_faction);
            let Some(f) = of.filter(|f| !f.is_empty()) else {
                continue;
            };
            if orders.goes(m.index) {
                leaves = true;
            } else {
                new.get_or_insert_with(|| f.clone());
            }
        }
    }
    (new.is_some() || leaves).then_some(new)
}

/// Gives a location its second faction; false when it is there already or
/// nobody knows it.
pub(crate) fn set_second_faction(
    content: &MapContent,
    loc: &mut Location,
    faction: Option<String>,
) -> bool {
    let known = match &faction {
        Some(f) => content.faction(f).map(|f| Some(f.identifier.clone())),
        None => Some(None),
    };
    let Some(new) = known else {
        tracing::error!("no faction {faction:?} for {}", loc.display_name);
        return false;
    };
    let changes = loc.secondary_faction != new;
    loc.secondary_faction = new;
    changes
}

/// The side a gap is on when a room is on exactly one side of it.
fn edge(r: &Rect, horizontal: bool, rooms: &[Rect]) -> Option<Sides> {
    let (x, y) = (r.x + r.w / 2, r.y - r.h / 2);
    let beside = if horizontal {
        [
            ([r.x - 1, y], Sides::RIGHT),
            ([r.x + r.w + 1, y], Sides::LEFT),
        ]
    } else {
        [
            ([x, r.y + 1], Sides::BOTTOM),
            ([x, r.y - r.h - 1], Sides::TOP),
        ]
    };
    let inside = |p: [i32; 2]| {
        rooms
            .iter()
            .any(|h| p[0] > h.x && p[0] < h.x + h.w && p[1] < h.y && p[1] > h.bottom())
    };
    match beside.map(|(p, side)| (inside(p), side)) {
        [(true, side), (false, _)] | [(false, _), (true, side)] => Some(side),
        _ => None,
    }
}
