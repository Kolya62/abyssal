// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item queries and the take/equip helpers the objectives use.
//!
//! Rules: docs/specs/ai-core.md §3.9 (take item, simplified: hands or the
//! wearable's slots, occupants moved to a free slot or dropped),
//! docs/specs/ai-human.md §7.2 (diving gear), docs/specs/ai-objectives.md
//! §1.3 (ignored by AI), §1.4 (tags).

use abyssal_content::prefabs::inventory::slot;
use bevy_ecs::prelude::{Entity, World};

use crate::EntityId;
use crate::sim::interaction::reach::Spaces;
use crate::sim::inventory::{
    Facts, Inventories, InventoryDefs, PutOptions, with_world_inventories,
};
use crate::sim::{EntityIndex, GameId, ItemCondition, ItemRef};

/// The game id of an entity.
pub fn id_of(world: &World, e: Entity) -> Option<EntityId> {
    world.get::<GameId>(e).map(|g| g.0)
}

/// The entity of a game id.
pub fn entity_of(world: &World, id: EntityId) -> Option<Entity> {
    world.get_resource::<EntityIndex>()?.get(id)
}

/// The item's prefab identifier.
pub fn identifier(world: &World, e: Entity) -> Option<String> {
    let prefab = world.get::<ItemRef>(e)?.prefab;
    Some(
        world
            .get_resource::<InventoryDefs>()?
            .0
            .get(prefab)?
            .identifier
            .clone(),
    )
}

/// The item's display name as a text argument of a speech line.
pub fn name_arg(world: &World, e: Entity) -> String {
    identifier(world, e).map_or_else(String::new, |i| format!("@entityname.{i}"))
}

impl crate::sim::Simulation {
    /// The item's tags (instance tags, else the prefab's).
    pub fn tags_of_item(&self, id: EntityId) -> Vec<String> {
        entity_of(self.world(), id).map_or_else(Vec::new, |e| item_tags(self.world(), e))
    }

    /// The item's quality level (−1 poor … 3 masterwork; 0 normal).
    pub fn quality_of_item(&self, id: EntityId) -> i32 {
        entity_of(self.world(), id)
            .and_then(|e| {
                self.world()
                    .get::<crate::sim::fabricators::run::ItemQuality>(e)
            })
            .map_or(0, |q| q.0)
    }
}

/// The item's tags (instance tags, else the prefab's).
pub fn item_tags(world: &World, e: Entity) -> Vec<String> {
    item_tags_of(world, e).to_vec()
}

/// The same without a copy.
pub fn item_tags_of(world: &World, e: Entity) -> &[String] {
    if let Some(id) = id_of(world, e)
        && let Some(p) = world
            .get_resource::<crate::sim::inventory::Placements>()
            .and_then(|p| p.0.get(&id))
    {
        return &p.tags;
    }
    world
        .get::<ItemRef>(e)
        .and_then(|r| {
            world
                .get_resource::<InventoryDefs>()?
                .0
                .get(r.prefab)
                .map(|d| d.tags.as_slice())
        })
        .unwrap_or_default()
}

/// The tags of an item kind.
pub fn prefab_tags(world: &World, identifier: &str) -> Vec<String> {
    world
        .get_resource::<InventoryDefs>()
        .and_then(|d| {
            d.0.iter()
                .find(|d| d.identifier.eq_ignore_ascii_case(identifier))
        })
        .map(|d| d.tags.clone())
        .unwrap_or_default()
}

/// The item lies inside another item.
pub fn in_container(world: &World, item: Entity) -> bool {
    id_of(world, item).is_some_and(|id| {
        world
            .get_resource::<Inventories>()
            .is_some_and(|s| s.container_of(id).is_some())
    })
}

/// The item matches a tag or identifier (case-insensitive).
pub fn matches(world: &World, e: Entity, tag_or_id: &str) -> bool {
    identifier(world, e).is_some_and(|i| i.eq_ignore_ascii_case(tag_or_id))
        || item_tags(world, e)
            .iter()
            .any(|t| t.eq_ignore_ascii_case(tag_or_id))
}

/// The item has a tag.
pub fn has_tag(world: &World, e: Entity, tag: &str) -> bool {
    item_tags(world, e)
        .iter()
        .any(|t| t.eq_ignore_ascii_case(tag))
}

/// Ignored by AI (`ignorebyai` tag; ordered-to-ignore marks are on the
/// crew state).
pub fn ignored_by_ai(world: &World, e: Entity) -> bool {
    if has_tag(world, e, "ignorebyai") {
        return true;
    }
    let Some(id) = id_of(world, e) else {
        return false;
    };
    world
        .get_resource::<crate::sim::crew::CrewState>()
        .is_some_and(|c| {
            c.ignored
                .iter()
                .any(|t| matches!(t, crate::sim::crew::OrderTarget::Entity(x) if *x == id))
        })
}

/// The bot may take the item from where it is (`Item.HasAccess`): nobody
/// told it not to, and the rules of the containers it is in let the bot in.
pub fn accessible(world: &World, me: Entity, item: Entity) -> bool {
    use super::objectives::get_item::container_access;
    let root = root_of(world, item);
    if ignored_by_ai(world, item) || !container_access(world, me, item, false) {
        return false;
    }
    if root == me {
        return true;
    }
    let direct = id_of(world, item)
        .and_then(|i| world.get_resource::<Inventories>()?.container_of(i))
        .and_then(|c| entity_of(world, c));
    let open = |c: Entity| {
        !ignored_by_ai(world, c)
            && container_access(world, me, c, false)
            && container_access(world, me, c, true)
    };
    super::nav::interactable(world, me, root)
        && direct.is_none_or(open)
        && (root == item || Some(root) == direct || open(root))
}

/// Condition percentage (0…100).
pub fn condition_pct(world: &World, e: Entity) -> f32 {
    world.get::<ItemCondition>(e).map_or(100.0, |c| {
        if c.max > 0.0 {
            c.value / c.max * 100.0
        } else {
            0.0
        }
    })
}

/// Every item in the character's inventory, recursively (slot order).
pub fn inventory_items(world: &World, character: Entity) -> Vec<Entity> {
    let Some(id) = id_of(world, character) else {
        return Vec::new();
    };
    let Some(store) = world.get_resource::<Inventories>() else {
        return Vec::new();
    };
    let Some(inv) = store.character_inventory(id) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut queue: Vec<EntityId> = store.get(inv).map(|i| i.all_items()).unwrap_or_default();
    queue.reverse();
    while let Some(item) = queue.pop() {
        if let Some(e) = entity_of(world, item)
            && !out.contains(&e)
        {
            out.push(e);
        }
        for &own in store.owned_by(item) {
            let mut inner = store.get(own).map(|i| i.all_items()).unwrap_or_default();
            inner.reverse();
            queue.extend(inner);
        }
    }
    out
}

/// Items in the character's hands.
pub fn held(world: &World, character: Entity) -> Vec<Entity> {
    let (Some(id), Some(store)) = (id_of(world, character), world.get_resource::<Inventories>())
    else {
        return Vec::new();
    };
    store
        .held_items(id)
        .into_iter()
        .filter_map(|i| entity_of(world, i))
        .collect()
}

/// Items worn (wearables equipped).
pub fn worn(world: &World, character: Entity) -> Vec<Entity> {
    let Some(id) = id_of(world, character) else {
        return Vec::new();
    };
    let Some(store) = world.get_resource::<Inventories>() else {
        return Vec::new();
    };
    let Some(f) = crate::sim::inventory::EcsFacts::new(world) else {
        return Vec::new();
    };
    store
        .worn_items(&f, id)
        .into_iter()
        .filter_map(|(i, _)| entity_of(world, i))
        .collect()
}

/// Wears a diving suit (tag `deepdiving`, §7.2; depth suitability is
/// always met without a level).
pub fn has_diving_suit(world: &World, character: Entity) -> bool {
    worn(world, character)
        .into_iter()
        .any(|i| has_tag(world, i, "deepdiving"))
}

/// The first inventory item matching one of `tags` with condition > 0.
pub fn find_in_inventory(world: &World, character: Entity, tags: &[&str]) -> Option<Entity> {
    inventory_items(world, character).into_iter().find(|&i| {
        tags.iter().any(|t| matches(world, i, t))
            && world.get::<ItemCondition>(i).is_none_or(|c| c.value > 0.0)
    })
}

/// The item is in the character's inventory (any depth).
pub fn owns(world: &World, character: Entity, item: Entity) -> bool {
    inventory_items(world, character).contains(&item)
}

/// The root container or owner of an item (the item itself when loose).
pub fn root_of(world: &World, item: Entity) -> Entity {
    let Some(id) = id_of(world, item) else {
        return item;
    };
    let Some(store) = world.get_resource::<Inventories>() else {
        return item;
    };
    let mut at = id;
    for _ in 0..16 {
        let Some(p) = store.parent(at) else {
            break;
        };
        let owner = store
            .get(p)
            .and_then(|i| i.owner_item().or(i.owner_character()));
        match owner {
            Some(o) => at = o,
            None => break,
        }
    }
    entity_of(world, at).unwrap_or(item)
}

/// World position of an item (its rect centre; contained items: the root).
pub fn world_pos(world: &World, item: Entity) -> Option<[f32; 2]> {
    let root = root_of(world, item);
    if let Some(rd) = world.get::<crate::sim::characters::Ragdoll>(root) {
        let physics = world.get_resource::<crate::sim::Physics>()?;
        let pose = rd.collider_pose(physics.0.solver())?;
        return Some(Spaces::capture(world).to_world(pose.position, rd.sub));
    }
    let spaces = Spaces::capture(world);
    crate::sim::interaction::reach::item_geo(world, root, &spaces).map(|g| g.rect.center())
}

/// Remembers the container (an item, not a character) the item lies in,
/// before a bot takes it (Abyssal: diving gear goes back there,
/// `ai-human.md` §7.4).
pub fn remember_origin(world: &mut World, item: Entity) {
    let Some(iid) = id_of(world, item) else {
        return;
    };
    let origin = world
        .get_resource::<Inventories>()
        .and_then(|s| s.container_of(iid))
        .and_then(|c| entity_of(world, c))
        .filter(|&c| world.get::<crate::sim::characters::Character>(c).is_none());
    if let Some(c) = origin
        && let Some(mut o) = world.get_resource_mut::<super::GearOrigins>()
    {
        o.0.insert(item, c);
    }
}

/// Takes an item into the hands (or the wearable's slots with `wear`),
/// moving occupants to free slots or dropping them (`ai-core.md` §3.9).
pub fn take_and_equip(world: &mut World, character: Entity, item: Entity, wear: bool) -> bool {
    let (Some(cid), Some(iid)) = (id_of(world, character), id_of(world, item)) else {
        return false;
    };
    remember_origin(world, item);
    with_world_inventories(world, |s, f| {
        let Some(inv) = s.character_inventory(cid) else {
            return false;
        };
        let Some(def) = f.def(iid) else {
            return false;
        };
        let combos: Vec<u32> = if wear {
            Inventories::equip_slots(def)
        } else {
            def.allowed_slots()
                .into_iter()
                .filter(|&c| c != slot::ANY && c & (slot::RIGHT_HAND | slot::LEFT_HAND) != 0)
                .collect()
        };
        let opts = PutOptions {
            user: Some(cid),
            ..PutOptions::default()
        };
        if !combos.is_empty() && s.put_auto(f, iid, inv, Some(cid), Some(&combos), opts) {
            return true;
        }
        // Free the hands: move held items to a free general slot or drop.
        for held in s.held_items(cid) {
            if held == iid {
                continue;
            }
            let any = [slot::ANY];
            if !s.put_auto(f, held, inv, Some(cid), Some(&any), PutOptions::default()) {
                s.drop_item(f, held, Some(cid), true, false);
            }
        }
        if !combos.is_empty() && s.put_auto(f, iid, inv, Some(cid), Some(&combos), opts) {
            return true;
        }
        // Last resort: anywhere in the inventory.
        s.put_auto(f, iid, inv, Some(cid), None, opts)
    })
    .unwrap_or(false)
}

/// Equipped in the hands.
pub fn in_hands(world: &World, character: Entity, item: Entity) -> bool {
    held(world, character).contains(&item)
}

/// Puts an item into a container item (its first container).
pub fn contain(world: &mut World, character: Entity, container: Entity, item: Entity) -> bool {
    let (Some(cid), Some(con), Some(iid)) = (
        id_of(world, character),
        id_of(world, container),
        id_of(world, item),
    ) else {
        return false;
    };
    with_world_inventories(world, |s, f| {
        let Some(&inv) = s.owned_by(con).first() else {
            return false;
        };
        s.put_auto(f, iid, inv, Some(cid), None, PutOptions::default())
    })
    .unwrap_or(false)
}

/// The prefab's priority for bots (`ai-objectives.md` §11.2).
pub fn bot_priority(world: &World, item: Entity) -> f32 {
    world
        .get::<ItemRef>(item)
        .and_then(|r| {
            let prefabs = world.get_resource::<crate::sim::items::RuntimePrefabs>()?;
            prefabs.0.get(r.prefab)
        })
        .map_or(1.0, |p| p.bot_priority)
}

/// The usable items of a kind left in the main submarine, when the bot is
/// aboard it: what the "running low" lines count.
pub fn left_aboard(world: &World, me: Entity, tag: &str) -> Option<usize> {
    let main = crate::sim::pvp::home_of(world, crate::sim::info::team_of(world, me));
    let sub_of = super::conduct::sub_of;
    if main.is_none() || sub_of(world, me) != main {
        return None;
    }
    let all = world.get_resource::<crate::sim::EntityOrder>()?;
    let usable = |i: Entity| {
        sub_of(world, i) == main
            && has_tag(world, i, tag)
            && world.get::<ItemCondition>(i).is_some_and(|c| c.value > 1.0)
    };
    Some(all.items.iter().filter(|&&i| usable(i)).count())
}

/// Items in an item's own inventories.
pub fn contained(world: &World, container: Entity) -> Vec<Entity> {
    let (Some(id), Some(store)) = (id_of(world, container), world.get_resource::<Inventories>())
    else {
        return Vec::new();
    };
    store
        .owned_by(id)
        .iter()
        .flat_map(|&i| store.get(i).map(|v| v.all_items()).unwrap_or_default())
        .filter_map(|i| entity_of(world, i))
        .collect()
}

/// Drops an item from wherever it is (inventory or container).
pub fn drop_item(world: &mut World, dropper: Entity, item: Entity) -> bool {
    let (Some(cid), Some(iid)) = (id_of(world, dropper), id_of(world, item)) else {
        return false;
    };
    with_world_inventories(world, |s, f| {
        let was = s.parent(iid).is_some();
        s.drop_item(f, iid, Some(cid), true, false);
        was && s.parent(iid).is_none()
    })
    .unwrap_or(false)
}
