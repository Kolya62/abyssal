// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The orders of the crew in a save: written with the ids of the submarine
//! documents of the same save, and found again in the next round.
//!
//! Rules: `docs/specs/save-format.md` §5.9.6, §12.8.

use abyssal_core::collections::HashMap;

use abyssal_formats::save::session as saved;
use abyssal_sim::sim::crew::saved::{SavedOrder, SavedTarget};
use abyssal_sim::sim::crew::{Order, OrderTarget};
use abyssal_sim::{EntityId, EntityKind, IdRemap, Simulation, Submarine};
use abyssal_xml::Element;

use super::capture::IdMap;
use crate::session::GameSession;

/// `targettype` (§5.9.6).
const ENTITY: i32 = 0;
const POSITION: i32 = 1;
const WALL: i32 = 2;

/// The linked submarines of `main` in the order of their entity ids: the
/// index in the save is the place in this list.
fn linked(subs: &[Submarine], main: usize) -> Vec<Option<usize>> {
    let mut all: Vec<(u16, Option<usize>)> = subs.get(main).map_or_else(Vec::new, |s| {
        let placeholders = s.entities.iter().filter_map(|e| match &e.kind {
            EntityKind::LinkedSub(p) => Some((e.id.0, p.child)),
            _ => None,
        });
        placeholders.collect()
    });
    all.sort_by_key(|(id, _)| *id);
    all.into_iter().map(|(_, child)| child).collect()
}

fn file_id(el: &Element) -> Option<i64> {
    let id = el.attr("ID")?.trim().parse::<i32>().ok()?;
    Some(i64::from(id))
}

/// Visits the document of a submarine and those of its loaded linked ones.
fn documents(
    root: &Element,
    subs: &[Submarine],
    sub: usize,
    visit: &mut dyn FnMut(&Element, usize),
) {
    visit(root, sub);
    let placeholders = subs.get(sub).into_iter().flat_map(|s| &s.entities);
    let loaded = placeholders.filter_map(|e| match &e.kind {
        EntityKind::LinkedSub(p) => Some(p.child),
        _ => None,
    });
    let elements = root.children.iter().filter(|c| c.is("LinkedSubmarine"));
    for (el, child) in elements.zip(loaded) {
        if let Some(child) = child {
            documents(el, subs, child, visit);
        }
    }
}

/// Writes the orders of a round.
pub struct OrderWriter<'a> {
    sim: &'a Simulation,
    main: usize,
    linked: Vec<Option<usize>>,
    /// What hangs on the main submarine.
    connected: Vec<usize>,
    /// Written ids by submarine.
    ids: &'a HashMap<usize, IdMap>,
    /// The crew changes the submarine with this save: nothing an order
    /// points at will be there.
    switched: bool,
}

impl<'a> OrderWriter<'a> {
    /// `ids` are those of the documents of the same save.
    pub fn new(
        sim: &'a Simulation,
        subs: &[Submarine],
        main: usize,
        ids: &'a HashMap<usize, IdMap>,
        switched: bool,
    ) -> Self {
        Self {
            sim,
            main,
            linked: linked(subs, main),
            connected: sim.connected_submarines(main),
            ids,
            switched,
        }
    }

    /// The written id of an entity of submarine `sub`.
    fn written(&self, sub: usize, id: EntityId) -> Option<u32> {
        let id = self.ids.get(&sub)?.0.get(&id)?;
        u32::try_from(*id).ok()
    }

    /// The written id of the hull a character stands in.
    pub fn hull(&self, character: EntityId) -> Option<i32> {
        let b = self.sim.character_brief(character)?;
        let id = self.written(b.sub?, b.hull?)?;
        i32::try_from(id).ok()
    }

    /// The orders of a character, the most important first.
    pub fn orders(&self, character: EntityId) -> saved::Orders {
        let mut orders = self.sim.character_orders(character);
        orders.sort_by_key(|o| std::cmp::Reverse(o.manual_priority));
        // Those after one that cannot be saved move up.
        let mut raised = 0;
        let mut out = Vec::new();
        for o in &orders {
            match self.order(o, raised) {
                Some(o) => out.push(o),
                None => raised += 1,
            }
        }
        saved::Orders {
            orders: out,
            ..saved::Orders::default()
        }
    }

    fn order(&self, o: &Order, raised: i32) -> Option<saved::Order> {
        let sub = self.sim.order_target_sub(&o.target);
        let has_target = o.target != OrderTarget::None;
        let on_main = sub == Some(self.main);
        let link = self.linked.iter().position(|l| l.is_some() && *l == sub);
        let stays = !self.switched
            && (on_main || link.is_some() && sub.is_some_and(|s| self.connected.contains(&s)));
        if has_target && !stays && !o.prefab.can_be_generalized || o.manual_priority < 1 {
            return None;
        }
        let giver = o.giver.and_then(|g| self.sim.character_info(g));
        let mut out = saved::Order {
            id: o.identifier().to_owned(),
            priority: o.manual_priority + raised,
            option: (!o.option.is_empty()).then(|| o.option.clone()),
            order_giver: giver.map(|i| i.identity_hash()),
            on_main_sub: has_target && on_main,
            linked_sub_index: link.filter(|_| has_target && !on_main).map(|i| i as i32),
            ..saved::Order::default()
        };
        let id = |e: EntityId| sub.filter(|_| stays).and_then(|s| self.written(s, e));
        match &o.target {
            OrderTarget::None => {}
            OrderTarget::Entity(e) => out.target_id = id(*e),
            OrderTarget::Position { pos, hull } => {
                out.target_type = POSITION;
                if stays {
                    let origin = hull
                        .and_then(|h| self.sim.hull_center(h))
                        .unwrap_or_default();
                    out.target = Some(saved::OrderTarget {
                        hull_id: hull.and_then(id),
                        position: [pos[0] - origin[0], pos[1] - origin[1]],
                        ..saved::OrderTarget::default()
                    });
                }
            }
            OrderTarget::WallSection { wall, section } => {
                out.target_type = WALL;
                if stays {
                    out.structure_id = id(*wall);
                    out.wall_section_index = Some(*section as i32);
                }
            }
        }
        Some(out)
    }
}

/// Finds what the saved orders point at in a loaded round.
#[derive(Debug, Clone)]
pub struct OrderReader {
    main: usize,
    linked: Vec<Option<usize>>,
    remaps: HashMap<usize, IdRemap>,
}

impl OrderReader {
    /// `root` is the document `main` was loaded from.
    pub fn new(root: &Element, subs: &[Submarine], main: usize) -> Self {
        let mut remaps = HashMap::default();
        documents(root, subs, main, &mut |doc, sub| {
            let ids = doc.children.iter().map(file_id);
            if let Some(s) = subs.get(sub)
                && let Ok(r) = IdRemap::new(ids, s.id_offset)
            {
                remaps.insert(sub, r);
            }
        });
        Self {
            main,
            linked: linked(subs, main),
            remaps,
        }
    }

    /// Visits every entity of the documents with its id in this round.
    pub fn visit(
        &self,
        root: &Element,
        subs: &[Submarine],
        main: usize,
        visit: &mut dyn FnMut(&Element, EntityId),
    ) {
        documents(root, subs, main, &mut |doc, sub| {
            let Some(remap) = self.remaps.get(&sub) else {
                return;
            };
            for el in &doc.children {
                let id = file_id(el).map(|f| remap.get(f));
                if let Some(id) = id.filter(|i| !i.is_null()) {
                    visit(el, id);
                }
            }
        });
    }

    /// Gives the crew the orders of its records: (index in the campaign's
    /// crew, character).
    pub fn restore(&self, sim: &mut Simulation, session: &GameSession, crew: &[(usize, EntityId)]) {
        let Some(c) = session.campaign() else { return };
        let mut givers: HashMap<i32, EntityId> = HashMap::default();
        for (_, id) in crew {
            if let Some(info) = sim.character_info(*id) {
                givers.entry(info.identity_hash()).or_insert(*id);
            }
        }
        for (index, id) in crew {
            let record = c.crew.characters.get(*index);
            if let Some(o) = record.and_then(|r| r.orders.as_ref()) {
                let list = self.orders(sim, o, &|g| givers.get(&g).copied());
                sim.restore_orders(*id, list);
            }
        }
    }

    /// The orders of a character record; `giver` finds a character by its
    /// info identifier.
    pub fn orders(
        &self,
        sim: &Simulation,
        orders: &saved::Orders,
        giver: &dyn Fn(i32) -> Option<EntityId>,
    ) -> Vec<SavedOrder> {
        let one = |o: &saved::Order| SavedOrder {
            identifier: o.id.clone(),
            option: o.option.clone().unwrap_or_default(),
            priority: o.priority,
            giver: o.order_giver.and_then(giver),
            target: self.target(sim, o),
            needs_place: o.target_type != ENTITY,
        };
        orders.orders.iter().map(one).collect()
    }

    fn target(&self, sim: &Simulation, o: &saved::Order) -> SavedTarget {
        let id = match o.target_type {
            POSITION => o.target.as_ref().and_then(|t| t.hull_id),
            WALL => o.structure_id,
            _ => o.target_id,
        };
        let Some(id) = id.filter(|i| *i != 0) else {
            return if o.target_type == ENTITY {
                SavedTarget::Known(OrderTarget::None)
            } else {
                SavedTarget::Elsewhere
            };
        };
        let sub = if o.on_main_sub {
            Some(self.main)
        } else {
            let index = o.linked_sub_index.and_then(|i| usize::try_from(i).ok());
            index.and_then(|i| *self.linked.get(i)?)
        };
        let Some(remap) = sub.and_then(|s| self.remaps.get(&s)) else {
            return SavedTarget::Elsewhere;
        };
        let e = remap.get(i64::from(id));
        if e.is_null() || !sim.has_entity(e) {
            return SavedTarget::Gone;
        }
        SavedTarget::Known(match o.target_type {
            POSITION => {
                let Some(c) = sim.hull_center(e) else {
                    return SavedTarget::Elsewhere;
                };
                let p = o.target.as_ref().map_or([0.0; 2], |t| t.position);
                OrderTarget::Position {
                    pos: [c[0] + p[0], c[1] + p[1]],
                    hull: Some(e),
                }
            }
            WALL => OrderTarget::WallSection {
                wall: e,
                section: o
                    .wall_section_index
                    .and_then(|i| usize::try_from(i).ok())
                    .unwrap_or(0),
            },
            _ => OrderTarget::Entity(e),
        })
    }
}
