// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Loading machines: ammunition into loaders, empty tanks and cells into
//! what refills them.
//!
//! Rules: docs/specs/ai-objectives.md §17.4 (load item; the loop is in
//! [`super::loops`]).
//!
//! Not modelled: conditions of an effect on an item's tags when the wanted
//! kinds are worked out; "being filled right now" is only noticed for items
//! in a container that is a target itself.

use bevy_ecs::prelude::{Entity, World};

use super::carry::{MoveItem, Room, used_up};
use super::stowing::{fits, holder, in_reachable_sub};
use super::{distance_factor, to_host_m};
use crate::sim::ai::items;
use crate::sim::ai::manager::LOWEST_ORDER;
use crate::sim::ai::objective::{Cx, Kind, Objective};
use crate::sim::inventory::{EcsFacts, Inventories, InventoryDefs};
use crate::sim::items::RuntimePrefabs;
use crate::sim::{EntityOrder, ItemRef};
use abyssal_content::status_effects::{CompareOp, ConditionKind, parse_conditional};
use abyssal_xml::Element;

// Matches original behaviour: `ai-objectives.md` §17.4.
const MAX_DISTANCE: f32 = 5000.0;
const NEAR: f32 = 0.9;
const CARRIED_BONUS: f32 = 90.0;

/// What is loaded where.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Task {
    /// Tags or identifiers of the containers.
    pub containers: Vec<String>,
    /// Empty items are the used up ones (else the full ones are).
    pub empty: bool,
    /// The order's option.
    pub option: String,
}

impl Task {
    /// The task of an order's option.
    pub fn new(containers: Vec<String>, option: &str) -> Self {
        let fuel = "refuelableitem";
        Self {
            empty: option.eq_ignore_ascii_case("turretammo")
                || option.eq_ignore_ascii_case(fuel)
                || containers.iter().any(|c| c.eq_ignore_ascii_case(fuel)),
            containers,
            option: option.to_owned(),
        }
    }

    /// The item is a container of this task.
    pub fn is_container(&self, world: &World, item: Entity) -> bool {
        self.containers
            .iter()
            .any(|t| items::matches(world, item, t))
    }
}

/// A container that something may be brought to.
pub fn valid_container(world: &World, me: Entity, c: Entity, task: &Task) -> bool {
    let Some(id) = items::id_of(world, c) else {
        return false;
    };
    let Some(full) = taken(world, c) else {
        return false;
    };
    if full
        && !items::contained(world, c)
            .into_iter()
            .any(|i| used_up(world, i, task.empty))
    {
        return false;
    }
    let root = items::root_of(world, c);
    let carried = root != me
        && world
            .get::<crate::sim::characters::Character>(root)
            .is_some();
    !carried
        && in_reachable_sub(world, me, c)
        && !crate::sim::ballast_flora::claimed_by_flora(world, c)
        && items::accessible(world, me, c)
        && powered(world, id)
}

/// Something lies in every slot of the container; `None` without slots.
fn taken(world: &World, container: Entity) -> Option<bool> {
    let store = world.get_resource::<Inventories>()?;
    let inv = *store.owned_by(items::id_of(world, container)?).first()?;
    Some(store.get(inv)?.slots.iter().all(|s| !s.is_empty()))
}

/// A machine that needs power has it.
fn powered(world: &World, id: crate::EntityId) -> bool {
    let Some(net) = world.get_resource::<crate::sim::power::PowerNet>() else {
        return true;
    };
    let Some(i) = net.item_index(id) else {
        return true;
    };
    net.items()[i]
        .devices
        .iter()
        .map(|&d| &net.devices()[d])
        .next()
        .is_none_or(|d| d.power_consumption <= 0.0 || net.voltage(d) >= d.min_voltage())
}

/// The effect drains (`empty`) or fills the condition of what it works on.
fn changes_condition(effect: &Element, empty: bool) -> bool {
    effect
        .attr("condition")
        .and_then(|v| v.trim().parse::<f32>().ok())
        .is_some_and(|v| if empty { v < 0.0 } else { v > 0.0 })
}

/// The effect works on items with these tags at all: with conditions, one
/// of them has to be a test for one of the tags.
fn meets_conditions(effect: &Element, tags: &[String]) -> bool {
    let mut conditions = effect.children_named("conditional").peekable();
    if conditions.peek().is_none() {
        return true;
    }
    conditions
        .flat_map(|c| parse_conditional(c, &mut Vec::new()))
        .filter(|c| c.kind == ConditionKind::HasTag)
        .any(|c| {
            tags.iter().any(|t| {
                let hits = c.tags.iter().filter(|x| x.eq_ignore_ascii_case(t)).count();
                match c.op {
                    CompareOp::NotEquals => hits == 0,
                    _ => hits == c.tags.len(),
                }
            })
        })
}

fn names(el: &Element, attributes: &[&str]) -> Vec<String> {
    attributes
        .iter()
        .filter_map(|a| el.attr(a))
        .flat_map(|v| v.split(','))
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .collect()
}

/// The kinds of items bots bring to a container (prefab identifiers).
pub fn wanted_kinds(world: &World, container: Entity, empty: bool) -> Vec<String> {
    let (Some(prefab), Some(all), Some(defs)) = (
        world.get::<ItemRef>(container).map(|r| r.prefab),
        world.get_resource::<RuntimePrefabs>(),
        world.get_resource::<InventoryDefs>(),
    ) else {
        return Vec::new();
    };
    let Some(p) = all.0.get(prefab) else {
        return Vec::new();
    };
    let refills = |c: &Element| {
        c.attr("allowbotrefills")
            .is_none_or(|v| !v.trim().eq_ignore_ascii_case("false"))
    };
    const ITEMS: &[&str] = &["items", "identifiers", "identifier", "tags"];
    // Every containable entry with its element.
    let mut entries: Vec<(&Element, Vec<String>)> = Vec::new();
    for c in &p.components {
        if !c.name.eq_ignore_ascii_case("itemcontainer") {
            continue;
        }
        let subs = c.element.children_named("subcontainer");
        for holder in std::iter::once(&c.element).chain(subs) {
            for e in holder.children_named("containable").filter(|e| refills(e)) {
                entries.push((e, names(e, ITEMS)));
            }
        }
    }
    let fits = |names: &[String], d: &abyssal_content::prefabs::inventory::InventoryDef| {
        names.iter().any(|n| {
            d.identifier.eq_ignore_ascii_case(n) || d.tags.iter().any(|t| t.eq_ignore_ascii_case(n))
        })
    };
    let possible: Vec<_> = defs
        .0
        .iter()
        .filter(|d| entries.iter().any(|(_, n)| fits(n, d)))
        .collect();
    // What the container's effects drain or fill.
    let targets = [
        "targetitems",
        "targetnames",
        "targetidentifiers",
        "targettags",
    ];
    let mut worked_on: Vec<(&Element, Vec<String>)> = Vec::new();
    for c in &p.components {
        for e in c.element.children_named("statuseffect") {
            if changes_condition(e, empty) {
                worked_on.push((e, names(e, &targets)));
            }
        }
    }
    for (el, n) in &entries {
        for e in el.children_named("statuseffect") {
            if changes_condition(e, empty) {
                let mut list = n.clone();
                list.extend(names(e, &targets));
                worked_on.push((e, list));
            }
        }
    }
    let narrowed: Vec<String> = possible
        .iter()
        .filter(|d| {
            worked_on
                .iter()
                .any(|(e, n)| fits(n, d) && meets_conditions(e, &d.tags))
        })
        .map(|d| d.identifier.clone())
        .collect();
    if narrowed.is_empty() {
        possible.iter().map(|d| d.identifier.clone()).collect()
    } else {
        narrowed
    }
}

/// Load item (§17.4).
#[derive(Debug, Clone, PartialEq)]
pub struct LoadItem {
    /// The container.
    pub container: Entity,
    task: Task,
    kinds: Vec<String>,
    item: Option<Entity>,
    ignored: Vec<Entity>,
    carry: Option<u64>,
    /// The item is in.
    pub done: bool,
}

impl LoadItem {
    /// An objective node.
    pub fn objective(world: &World, uid: u64, container: Entity, task: &Task) -> Objective {
        let s = Self {
            container,
            kinds: wanted_kinds(world, container, task.empty),
            task: task.clone(),
            item: None,
            ignored: Vec::new(),
            carry: None,
            done: false,
        };
        let mut o = Objective::new(uid, "load item", Kind::Load(Box::new(s)));
        o.option.clone_from(&task.option);
        o
    }

    /// Reset.
    pub fn reset(&mut self) {
        self.carry = None;
    }

    /// Something is on its way.
    pub fn busy(&self) -> bool {
        self.carry.is_some()
    }

    /// The item may be brought (§17.4).
    fn valid(&self, cx: &Cx<'_>, item: Entity) -> bool {
        let (w, me) = (&*cx.world, cx.me());
        let Some(kind) = items::identifier(w, item) else {
            return false;
        };
        if !self.kinds.contains(&kind)
            || self.ignored.contains(&item)
            || (cx.on_player_team() && crate::sim::ai::theft::illegitimate(w, item))
        {
            return false;
        }
        let root = items::root_of(w, item);
        if root != me && w.get::<crate::sim::characters::Character>(root).is_some() {
            return false;
        }
        let mut at = holder(w, item);
        let direct = at;
        while let Some(c) = at {
            if items::has_tag(w, c, "donttakeitems")
                || items::has_tag(w, c, "donttakeitemsunlessemergency")
            {
                return false;
            }
            at = holder(w, c);
        }
        if used_up(w, item, self.task.empty)
            || !items::accessible(w, me, item)
            || !fits(w, me, item)
        {
            return false;
        }
        let Some(c) = direct else {
            return true;
        };
        if self.task.empty && items::has_tag(w, c, "diving") {
            return false;
        }
        if !self.task.empty && at_home(w, item, c) {
            return false;
        }
        !(self.task.is_container(w, c) && valid_container(w, me, c, &self.task))
    }

    /// Room for the item, or something in the container that may leave.
    fn has_room(&self, cx: &Cx<'_>, item: Entity) -> bool {
        let w = &*cx.world;
        let free = (|| {
            let store = w.get_resource::<Inventories>()?;
            let f = EcsFacts::new(w)?;
            let inv = *store.owned_by(items::id_of(w, self.container)?).first()?;
            store.container_find_slot(&f, items::id_of(w, item)?, inv)
        })();
        free.is_some()
            || items::contained(w, self.container)
                .into_iter()
                .any(|i| used_up(w, i, self.task.empty))
    }

    /// The best item to bring.
    fn choose(&self, cx: &mut Cx<'_>) -> Option<Entity> {
        let here: Vec<String> = items::contained(cx.world, self.container)
            .into_iter()
            .filter_map(|i| items::identifier(cx.world, i))
            .collect();
        let mut found: Vec<(f32, Entity)> = Vec::new();
        for &i in &cx.world.resource::<EntityOrder>().items {
            // Only what lies where the bot may help itself: an outpost's
            // people leave a docked submarine's things alone.
            if !in_reachable_sub(cx.world, cx.me(), i) || !self.valid(cx, i) {
                continue;
            }
            let Some(p) = items::world_pos(cx.world, i) else {
                continue;
            };
            let full = items::condition_pct(cx.world, i) / 100.0;
            let mut q = if self.task.empty { full } else { 1.0 - full };
            if !items::identifier(cx.world, i).is_some_and(|k| here.contains(&k)) {
                q /= 2.0;
            }
            q *= distance_factor(cx.body.world, p, 0.0, 5.0, 10_000.0, 1.0);
            if q > 0.0 {
                found.push((q, i));
            }
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        found
            .into_iter()
            .map(|(_, i)| i)
            .find(|&i| reachable(cx, i))
    }

    /// Priority.
    pub fn priority(&mut self, o: &mut Objective, cx: &mut Cx<'_>) -> f32 {
        let Some(item) = self.item else {
            return 0.0;
        };
        if !valid_container(cx.world, cx.me(), self.container, &self.task) {
            return 0.0;
        }
        let Some(p) = items::world_pos(cx.world, item) else {
            return 0.0;
        };
        let f = distance_factor(cx.body.world, p, 0.0, 5.0, MAX_DISTANCE, NEAR);
        let carried = items::owns(cx.world, cx.me(), item);
        let (bonus, less) = if carried {
            (CARRIED_BONUS, 1.0)
        } else {
            (0.0, 2.0)
        };
        let t = ((o.devotion + bonus) / 100.0 + f * o.modifier).clamp(0.0, 1.0);
        let there = holder(cx.world, item) == Some(self.container);
        if self.carry.is_some()
            && !there
            && (!self.valid(cx, item) || !self.has_room(cx, item))
            && let Some(m) = o.subs.iter_mut().find(|s| Some(s.uid) == self.carry)
        {
            m.abandon = true;
        }
        let v = (LOWEST_ORDER - less) * t;
        if taken(cx.world, self.container) == Some(true) {
            v / 4.0
        } else {
            v
        }
    }

    /// Act.
    pub fn act(&mut self, o: &mut Objective, cx: &mut Cx<'_>) {
        let Some(item) = self.item else {
            self.item = self.choose(cx);
            if self.item.is_none() {
                self.say_missing(cx);
                o.abandon = true;
            }
            cx.brain.wander = true;
            return;
        };
        if self.carry.is_some() {
            return;
        }
        if !self.valid(cx, item) {
            self.ignore();
            return;
        }
        let uid = cx.uid();
        let mut m = MoveItem::fetching(item, self.container, true);
        m.room = Some(Room {
            wanted: self.kinds.clone(),
            empty: Some(self.task.empty),
            store: true,
        });
        m.allow_gear = cx.orders.has("loaditems") || cx.orders.has("refuelitems");
        self.carry = Some(o.add_sub(m.objective(uid), false));
    }

    fn say_missing(&self, cx: &mut Cx<'_>) {
        if !cx.on_player_team() || cx.orders.current_order.is_none() {
            return;
        }
        let name = items::name_arg(cx.world, self.container);
        let special = format!("dialogcannotfindloadable.{}", self.task.option);
        cx.say_line(&crate::sim::ai::Line {
            identifier: &special,
            key: "dialogcannotfindloadable",
            fallback: Some("dialogcannotfindloadable"),
            args: &[("itemname", name)],
            delay: 0.0,
            interval: 20.0,
        });
    }

    fn ignore(&mut self) {
        self.ignored.extend(self.item.take());
        self.carry = None;
    }

    /// The item is in, or could not be brought.
    pub fn on_child_done(
        &mut self,
        o: &mut Objective,
        _cx: &mut Cx<'_>,
        child: &Objective,
        done: bool,
    ) -> bool {
        if Some(child.uid) != self.carry {
            return false;
        }
        if done {
            self.carry = None;
            self.done = true;
            o.completed = true;
        } else {
            self.ignore();
        }
        true
    }
}

/// The item lies in a container meant for items in its condition.
fn at_home(world: &World, item: Entity, container: Entity) -> bool {
    let Some(p) = world
        .get::<ItemRef>(item)
        .and_then(|r| world.get_resource::<RuntimePrefabs>()?.0.get(r.prefab))
    else {
        return false;
    };
    let kind = items::identifier(world, container).unwrap_or_default();
    let tags = items::item_tags(world, container);
    p.supplies.preferred.iter().any(|x| {
        (x.min_condition > 0.0 || x.max_condition < 100.0) && x.primary_matches(&kind, &tags)
    })
}

/// The bot has a way to the item.
fn reachable(cx: &mut Cx<'_>, item: Entity) -> bool {
    if items::owns(cx.world, cx.me(), item) {
        return true;
    }
    let Some(p) = items::world_pos(cx.world, item) else {
        return false;
    };
    let t = to_host_m(cx.world, p, cx.body.sub);
    let node = |n: &crate::sim::ai::pathfinder::Node| n.hull.is_some();
    let opts = crate::sim::ai::nav::SeekOptions {
        node: Some(&node),
        ..crate::sim::ai::nav::SeekOptions::default()
    };
    !cx.nav().find(t, &opts).unreachable
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §17.4: an effect counts for the kinds of items its tag conditions
    /// let through.
    #[test]
    fn effects_with_tag_conditions() {
        let meets = |conditions: &str, tags: &[&str]| {
            let xml = format!("<StatusEffect>{conditions}</StatusEffect>");
            let doc = abyssal_xml::Document::parse(&xml).expect("xml");
            let tags: Vec<String> = tags.iter().map(|t| (*t).to_owned()).collect();
            meets_conditions(&doc.root, &tags)
        };
        assert!(meets("", &["cell"]));
        let cell = r#"<Conditional HasTag="cell"/>"#;
        assert!(meets(cell, &["cell"]) && !meets(cell, &["tank"]));
        let other = r#"<Conditional HasTag="neq cell"/>"#;
        assert!(meets(other, &["tank"]) && !meets(other, &["cell"]));
        // Another condition alone lets nothing through.
        assert!(!meets(r#"<Conditional Condition="gt 5"/>"#, &["cell"]));
    }
}
