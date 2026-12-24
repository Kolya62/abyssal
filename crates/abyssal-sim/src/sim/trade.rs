// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the store needs from the world: a scan of every item with the
//! facts of the sellable item rule and the owned counts, and immediate
//! delivery of a purchase to a character. The rules themselves live in
//! `abyssal-world` (`store::sellable`).
//!
//! Rules: docs/specs/store.md §5.5, §6.1–§6.3, §9.4 (owned label).

use abyssal_content::prefabs::inventory::{InventoryDef, slot};
use bevy_ecs::prelude::{Entity, World};

use crate::EntityId;
use crate::sim::characters::Ragdoll;
use crate::sim::interaction::ItemInteract;
use crate::sim::inventory::{
    Facts, InvId, Inventories, Inventory, InventoryDefs, Kind, Owner, PutOptions,
    with_world_inventories,
};
use crate::sim::supplies::PlacedOrigin;
use crate::sim::weapons::spawn;
use crate::sim::{EntityOrder, GameId, ItemCondition, ItemRef, Simulation, SubIndex};

/// A container above an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TradeContainer {
    /// The container item.
    pub item: EntityId,
    /// `drawinventory`.
    pub draws_inventory: bool,
    /// Access allowed and not locked.
    pub accessible: bool,
    /// Tagged `dontsellitems`, or a circuit box.
    pub dont_sell: bool,
    /// Interactable (not hidden, not non-interactable).
    pub interactable: bool,
    /// The container sits directly in a character slot whose flags are
    /// given (0 when not in a character inventory).
    pub character_slots: u32,
}

/// One item as the store sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct TradeItem {
    /// The item.
    pub id: EntityId,
    /// Prefab identifier.
    pub prefab: String,
    /// Condition in percent of the maximum.
    pub condition_percent: f32,
    /// Submarine index.
    pub sub: Option<usize>,
    /// The character whose inventory holds it (directly or in containers).
    pub character: Option<EntityId>,
    /// Flags of the character slots it occupies directly (0 otherwise).
    pub slots: u32,
    /// The slot flag sets the prefab may go into.
    pub allowed_slots: Vec<u32>,
    /// Containers above it, innermost first.
    pub containers: Vec<TradeContainer>,
    /// Items directly inside it.
    pub contents: Vec<EntityId>,
    /// One of its containers removes its contents on deconstruction.
    pub removes_contents_on_deconstruct: bool,
    /// An attachable item that is attached.
    pub attached: bool,
    /// A wire with a connection.
    pub connected_wire: bool,
    /// Interactable.
    pub interactable: bool,
    /// Placed by the supply placer in a non-player outpost or submarine.
    pub placed_non_player: bool,
}

fn gid(world: &World, e: Entity) -> Option<EntityId> {
    world.get::<GameId>(e).map(|g| g.0)
}

fn interactable(world: &World, e: Entity) -> bool {
    !world
        .get::<ItemInteract>(e)
        .is_some_and(|i| i.non_interactable || i.hidden)
}

/// The flags of the character slots `item` occupies in `inv`.
fn slot_flags(store: &Inventories, inv: InvId, item: EntityId) -> u32 {
    let Some(i) = store.get(inv) else { return 0 };
    match &i.kind {
        Kind::Character(c) => i
            .find_all(item)
            .into_iter()
            .filter_map(|s| c.types.get(s).copied())
            .fold(0, |a, b| a | b),
        Kind::Item(_) => 0,
    }
}

impl Simulation {
    /// Every item with the facts of the store's rules, in item order.
    pub fn trade_items(&self) -> Vec<TradeItem> {
        let world = self.world();
        let Some(store) = world.get_resource::<Inventories>() else {
            return Vec::new();
        };
        let defs = world.get_resource::<InventoryDefs>();
        let index = |id: EntityId| world.resource::<crate::sim::EntityIndex>().get(id);
        let mut out = Vec::new();
        for &e in &world.resource::<EntityOrder>().items {
            let Some(id) = gid(world, e) else { continue };
            let Some(prefab) = world.get::<ItemRef>(e).map(|r| r.prefab) else {
                continue;
            };
            let def = defs.and_then(|d| d.0.get(prefab));
            let identifier = def.map_or_else(String::new, |d| d.identifier.clone());
            let condition_percent = world.get::<ItemCondition>(e).map_or(100.0, |c| {
                if c.max > 0.0 {
                    c.value / c.max * 100.0
                } else {
                    0.0
                }
            });
            // Walk up the container chain.
            let mut containers = Vec::new();
            let mut character = None;
            let mut slots = 0;
            let mut current = id;
            let mut first = true;
            let mut guard = 0;
            while let Some(inv) = store.parent(current) {
                guard += 1;
                if guard > 64 {
                    break;
                }
                let Some(i) = store.get(inv) else { break };
                match i.owner {
                    Owner::Character(c) => {
                        character = Some(c);
                        let f = slot_flags(store, inv, current);
                        if first {
                            slots = f;
                        } else if let Some(last) = containers.last_mut() {
                            let last: &mut TradeContainer = last;
                            last.character_slots = f;
                        }
                        break;
                    }
                    Owner::Item { item, .. } => {
                        let ce = index(item);
                        let cdef = i.container().map(|c| &c.def);
                        let circuit = ce.is_some_and(|ce| {
                            world
                                .get::<crate::sim::wiring::circuit_box::CircuitBox>(ce)
                                .is_some()
                        });
                        containers.push(TradeContainer {
                            item,
                            draws_inventory: cdef.is_some_and(|d| d.draw_inventory),
                            accessible: cdef.is_some_and(|d| d.allow_access) && !i.locked,
                            dont_sell: circuit
                                || ce.is_some_and(|ce| {
                                    crate::sim::ai::items::has_tag(world, ce, "dontsellitems")
                                }),
                            interactable: ce.is_some_and(|ce| interactable(world, ce)),
                            character_slots: 0,
                        });
                        current = item;
                        first = false;
                    }
                }
            }
            let mut contents = Vec::new();
            let mut removes = false;
            for &inv in store.owned_by(id) {
                if let Some(i) = store.get(inv) {
                    contents.extend(i.all_items());
                    removes |= i
                        .container()
                        .is_some_and(|c| c.def.remove_contained_items_on_deconstruct);
                }
            }
            let ends = self.wire_end_items(id);
            out.push(TradeItem {
                id,
                prefab: identifier,
                condition_percent,
                sub: world.get::<SubIndex>(e).map(|s| s.0),
                character,
                slots,
                allowed_slots: def.map_or_else(Vec::new, |d| {
                    d.pickables
                        .iter()
                        .flat_map(|p| p.combinations.iter().copied())
                        .collect()
                }),
                containers,
                contents,
                removes_contents_on_deconstruct: removes,
                attached: world.get::<ItemInteract>(e).is_some_and(|i| i.attached),
                connected_wire: world.get::<crate::sim::wiring::WireState>(e).is_some()
                    && ends.iter().any(Option::is_some),
                interactable: interactable(world, e),
                placed_non_player: world
                    .get::<PlacedOrigin>(e)
                    .is_some_and(|p| p.spawned_in_non_player),
            });
        }
        out
    }

    /// Immediate delivery of a purchase (§5.5): `quantity` items of the
    /// prefab created at the character and put into its inventory, else
    /// into a container it carries, else left on the floor. Returns the
    /// created items.
    pub fn deliver_to_character(
        &mut self,
        character: EntityId,
        identifier: &str,
        quantity: i32,
    ) -> Vec<EntityId> {
        let Some(prefab) = self.prefab_index(identifier) else {
            tracing::warn!("bought item \"{identifier}\" has no prefab");
            return Vec::new();
        };
        let world = self.world_mut();
        let Some(buyer) = world
            .get_resource::<crate::sim::EntityIndex>()
            .and_then(|i| i.get(character))
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for _ in 0..quantity.max(0) {
            let sub = world.get::<Ragdoll>(buyer).and_then(|r| r.sub);
            let target = crate::sim::effects::Target::Character(buyer);
            let at = crate::sim::effects::target_position(world, target).unwrap_or([0.0; 2]);
            let Some(id) = spawn::create_item(world, prefab, sub, at).and_then(|e| gid(world, e))
            else {
                continue;
            };
            out.push(id);
            if !hand_over(world, character, id) {
                crate::sim::item_bodies::ensure_body(world, id, None, 0.0);
            }
        }
        out
    }
}

/// Puts a bought item into the buyer's inventory, never by itself into a
/// slot of the health window (an implant would replace a limb), else into
/// the first container the buyer carries that shows what is in it.
fn hand_over(world: &mut World, character: EntityId, item: EntityId) -> bool {
    let put = PutOptions::default;
    // What the buyer carries when the item does not fit in directly.
    let carried = with_world_inventories(world, |s, f| {
        let Some(inv) = s.character_inventory(character) else {
            return Some(Vec::new());
        };
        let combinations: Vec<u32> = f
            .def(item)
            .map(InventoryDef::allowed_slots)
            .unwrap_or_default()
            .into_iter()
            .filter(|c| c & !slot::HEALTH_INTERFACE_SLOTS != 0)
            .collect();
        if s.put_auto(f, item, inv, None, Some(&combinations), put()) {
            return None;
        }
        Some(s.get(inv).map(Inventory::all_items).unwrap_or_default())
    });
    let carried = match carried {
        Some(None) => return true,
        Some(Some(carried)) => carried,
        None => return false,
    };
    let open: Vec<_> = carried
        .into_iter()
        .filter_map(|c| {
            let store = world.get_resource::<Inventories>()?;
            let first = *store.owned_by(c).first()?;
            let shown = store.get(first)?.container()?.def.draw_inventory;
            let e = world.resource::<crate::sim::EntityIndex>().get(c)?;
            let reachable = crate::sim::interaction::reach::container_accessible(world, e, 0);
            (shown && reachable).then_some(first)
        })
        .collect();
    with_world_inventories(world, |s, f| {
        open.into_iter()
            .any(|inv| s.put_auto(f, item, inv, None, None, put()))
    })
    .unwrap_or(false)
}

impl Simulation {
    /// The outposts of the player team, with their parts.
    pub fn player_outposts(&self) -> Vec<usize> {
        let access = self.world().get_resource::<crate::sim::info::SubAccess>();
        let all = access.iter().flat_map(|a| a.0.iter().enumerate());
        all.filter(|(_, s)| s.outpost && s.team == abyssal_content::jobs::Team::Team1)
            .map(|(i, _)| i)
            .collect()
    }

    /// The submarines of the player team (the main sub and its linked
    /// subs, `round-flow.md` §5.1 step 5).
    pub fn player_subs(&self) -> Vec<usize> {
        self.world()
            .get_resource::<crate::sim::info::SubAccess>()
            .map(|a| {
                a.0.iter()
                    .enumerate()
                    .filter(|(_, s)| s.team == abyssal_content::jobs::Team::Team1 && !s.outpost)
                    .map(|(i, _)| i)
                    .collect()
            })
            .unwrap_or_default()
    }
}
