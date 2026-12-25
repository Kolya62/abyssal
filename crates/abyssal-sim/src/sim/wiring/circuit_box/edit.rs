// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Editing a circuit box: components (with their resource), wires, moves,
//! labels and pin names.
//! Rules: `docs/specs/circuit-box.md` §3, §5, §6, §7.
//!
//! Single player: changes apply at once (the original spawns in game
//! through the entity spawner on its next flush, in the same tick). On a
//! client nothing changes: the server is asked ([`super::net`]).

use abyssal_xml::Element;
use bevy_ecs::prelude::{Entity, World};

use super::load::{apply_overrides, connect_backing};
use super::net::{BoxRequest, asks};
use super::spawn::{despawn_wired, spawn_wired};
use super::{
    BoxComponent, BoxLabel, BoxWire, CircuitBox, End, IoKind, box_entity, clamp_position, free_id,
    limits, rebuild_links, resolve_end,
};
use crate::EntityId;
use crate::sim::inventory::{Inventories, InventoryDefs};
use crate::sim::power::PowerNet;
use crate::sim::weapons::spawn::{Place, remove_item, spawn_item};
use crate::sim::wiring::{WiringLibrary, WiringSettings, entity};
use crate::sim::{EntityIndex, LocalRect, Simulation, SubIndex};

/// Why a circuit box change was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CircuitBoxError {
    /// No circuit box with this id.
    #[error("item {0} is not a circuit box")]
    NotABox(u16),
    /// The box is locked (§3).
    #[error("the circuit box is locked")]
    Locked,
    /// The container cannot take the item (§5.1 steps 2, 6; §6.1 step 7).
    #[error("the container is full")]
    ContainerFull,
    /// No applicable resource in the inventory (§5.1 step 3).
    #[error("no applicable resource")]
    NoResource,
    /// No free id (§2.6).
    #[error("no free id")]
    NoFreeId,
    /// Unknown prefab.
    #[error("unknown prefab {0}")]
    UnknownPrefab(String),
    /// A wire end does not exist.
    #[error("unknown wire end")]
    UnknownEnd,
    /// The ends are not a source and a different sink (§6.1 step 2).
    #[error("a wire needs a source and a sink")]
    Roles,
    /// Both ends on one component (§6.1 step 3).
    #[error("both ends are on the same component")]
    SameComponent,
    /// A component connector has no free wire slot (§6.1 step 4).
    #[error("the connector has no free wire slot")]
    NoWireSlot,
    /// A pin label longer than 32 characters (§7.2).
    #[error("a connection label is longer than 32 characters")]
    LabelTooLong,
    /// The item could not be created.
    #[error("the item could not be created")]
    SpawnFailed,
}

type R<T> = Result<T, CircuitBoxError>;

fn editor(world: &World) -> bool {
    world
        .get_resource::<WiringSettings>()
        .is_some_and(|s| s.editor)
}

fn get_box(world: &World, id: EntityId) -> R<(Entity, CircuitBox)> {
    let e = box_entity(world, id).ok_or(CircuitBoxError::NotABox(id.0))?;
    let bx = world
        .get::<CircuitBox>(e)
        .cloned()
        .ok_or(CircuitBoxError::NotABox(id.0))?;
    Ok((e, bx))
}

fn store_box(world: &mut World, e: Entity, bx: CircuitBox) {
    if let Some(mut b) = world.get_mut::<CircuitBox>(e) {
        *b = bx;
    }
    rebuild_links(world);
}

fn container_inv(
    world: &World,
    id: EntityId,
    index: usize,
) -> Option<crate::sim::inventory::InvId> {
    world
        .get_resource::<Inventories>()?
        .owned_by(id)
        .get(index)
        .copied()
}

/// The container can take one item of the prefab.
fn fits(world: &World, inv: crate::sim::inventory::InvId, prefab: usize) -> bool {
    let Some(def) = world
        .get_resource::<InventoryDefs>()
        .and_then(|d| d.0.get(prefab).cloned())
    else {
        return false;
    };
    let Some(store) = world.get_resource::<Inventories>() else {
        return false;
    };
    crate::sim::inventory::EcsFacts::new(world).is_some_and(|f| store.prefab_fits(&f, &def, inv))
}

/// The box's position and submarine (world position for spawns).
fn box_place(world: &World, id: EntityId) -> (Option<usize>, [f32; 2]) {
    let Some(e) = entity(world, id) else {
        return (None, [0.0; 2]);
    };
    let sub = world.get::<SubIndex>(e).map(|s| s.0);
    let local = world.get::<LocalRect>(e).map_or([0.0; 2], |r| r.0.center());
    let origin = sub
        .and_then(|s| {
            world
                .get_resource::<crate::sim::SubFrames>()
                .and_then(|f| f.world.get(s).copied())
        })
        .unwrap_or([0.0; 2]);
    (sub, [local[0] + origin[0], local[1] + origin[1]])
}

/// The applicable resource (§5.1): the character's items, recursively into
/// containers whose inventory is drawn, `fpgacircuit` last; the first that
/// is the chosen prefab or an `fpgacircuit`.
pub(crate) fn find_resource(world: &World, character: EntityId, prefab: usize) -> Option<EntityId> {
    let store = world.get_resource::<Inventories>()?;
    let lib = world.get_resource::<WiringLibrary>()?;
    let fpga = lib.by_identifier.get(limits::FPGA).copied();
    let prefab_of = |id: EntityId| {
        world
            .resource::<EntityIndex>()
            .get(id)
            .and_then(|e| world.get::<crate::sim::ItemRef>(e))
            .map(|r| r.prefab)
    };
    let mut list = Vec::new();
    let mut stack: Vec<EntityId> = store
        .character_inventory(character)
        .and_then(|i| store.get(i))
        .map(|i| i.all_items())
        .unwrap_or_default();
    stack.reverse();
    while let Some(item) = stack.pop() {
        if list.contains(&item) {
            continue;
        }
        list.push(item);
        for &inv in store.owned_by(item) {
            let Some(i) = store.get(inv) else { continue };
            if i.container().is_some_and(|c| c.def.draw_inventory) {
                let mut inner = i.all_items();
                inner.reverse();
                stack.extend(inner);
            }
        }
    }
    let (generic, exact): (Vec<EntityId>, Vec<EntityId>) = list
        .into_iter()
        .partition(|&i| prefab_of(i) == fpga && fpga.is_some());
    exact
        .into_iter()
        .chain(generic)
        .find(|&i| prefab_of(i) == Some(prefab) || (fpga.is_some() && prefab_of(i) == fpga))
}

impl Simulation {
    /// The circuit box of item `id`.
    pub fn circuit_box(&self, id: EntityId) -> Option<&CircuitBox> {
        let e = box_entity(self.world(), id)?;
        self.world().get::<CircuitBox>(e)
    }

    /// The applicable resource for placing `prefab` (§5.1).
    pub fn circuit_box_resource(&self, character: EntityId, prefab: usize) -> Option<EntityId> {
        find_resource(self.world(), character, prefab)
    }

    /// The saved `<CircuitBox>` element of item `id` (§9.1).
    pub fn circuit_box_element(&self, id: EntityId) -> Option<Element> {
        super::save_element(self.world(), id)
    }

    /// Sets a box's `Locked`.
    pub fn set_circuit_box_locked(&mut self, id: EntityId, locked: bool) -> R<()> {
        let (e, mut bx) = get_box(self.world(), id)?;
        bx.locked = locked;
        store_box(self.world_mut(), e, bx);
        Ok(())
    }

    /// Adds a component of `prefab` at `position` (§5.1); `character` is
    /// the player paying with a resource (none in editors). Returns the new
    /// component id.
    pub fn circuit_box_add_component(
        &mut self,
        character: Option<EntityId>,
        id: EntityId,
        prefab: usize,
        position: [f32; 2],
    ) -> R<u16> {
        let world = self.world_mut();
        let (e, mut bx) = get_box(world, id)?;
        if bx.is_locked() {
            return Err(CircuitBoxError::Locked);
        }
        let inv = container_inv(world, id, bx.component_container)
            .ok_or(CircuitBoxError::ContainerFull)?;
        if !fits(world, inv, prefab) {
            return Err(CircuitBoxError::ContainerFull);
        }
        if asks(
            world,
            id,
            &bx,
            BoxRequest::AddComponent { prefab, position },
        ) {
            return Ok(limits::NO_ID);
        }
        let resource = if editor(world) {
            limits::FPGA.to_owned()
        } else {
            let c = character.ok_or(CircuitBoxError::NoResource)?;
            let r = find_resource(world, c, prefab).ok_or(CircuitBoxError::NoResource)?;
            let ident = world
                .resource::<EntityIndex>()
                .get(r)
                .and_then(|x| world.get::<crate::sim::ItemRef>(x))
                .and_then(|x| {
                    world
                        .resource::<WiringLibrary>()
                        .prefabs
                        .get(&x.prefab)
                        .cloned()
                })
                .map(|p| p.identifier.clone())
                .ok_or(CircuitBoxError::NoResource)?;
            // Single player: the resource goes before the remaining checks
            // (§5.1 step 4 quirk).
            if let Some(re) = world.resource::<EntityIndex>().get(r) {
                remove_item(world, re);
            }
            ident
        };
        let new_id =
            free_id(bx.components.iter().map(|c| c.id)).ok_or(CircuitBoxError::NoFreeId)?;
        let (sub, at) = box_place(world, id);
        let (_, item) =
            spawn_wired(world, prefab, sub, at, Some(inv)).ok_or(CircuitBoxError::SpawnFailed)?;
        bx.components.push(BoxComponent {
            id: new_id,
            item,
            position: clamp_position(position),
            resource,
        });
        store_box(world, e, bx);
        Ok(new_id)
    }

    /// Removes components (§5.2): refunds their resources to `character`
    /// (in game), removes their items and every wire touching them.
    pub fn circuit_box_remove_components(
        &mut self,
        character: Option<EntityId>,
        id: EntityId,
        ids: &[u16],
    ) -> R<()> {
        let world = self.world_mut();
        let (e, mut bx) = get_box(world, id)?;
        if bx.is_locked() {
            return Err(CircuitBoxError::Locked);
        }
        if asks(world, id, &bx, BoxRequest::RemoveComponents(ids.to_vec())) {
            return Ok(());
        }
        let removed: Vec<BoxComponent> = bx
            .components
            .iter()
            .filter(|c| ids.contains(&c.id))
            .cloned()
            .collect();
        let in_game = !editor(world);
        for c in &removed {
            if in_game {
                refund(world, character, id, &c.resource);
            }
            bx.components.retain(|x| x.id != c.id);
            let touching: Vec<u16> = bx
                .wires
                .iter()
                .filter(|w| {
                    [&w.from, &w.to]
                        .iter()
                        .any(|end| matches!(end, End::Component { id: cid, .. } if *cid == c.id))
                })
                .map(|w| w.id)
                .collect();
            remove_wires(world, &mut bx, &touching);
            despawn_wired(world, c.item);
        }
        store_box(world, e, bx);
        Ok(())
    }

    /// Moves component nodes, input/output nodes and labels by `amount`
    /// (§5.3). Like the original's server, only access is checked here, not
    /// the lock; the interface refuses moves while locked.
    pub fn circuit_box_move(
        &mut self,
        id: EntityId,
        components: &[u16],
        io: &[IoKind],
        labels: &[u16],
        amount: [f32; 2],
    ) -> R<()> {
        let (e, mut bx) = get_box(self.world(), id)?;
        let wish = BoxRequest::Move {
            components: components.to_vec(),
            nodes: io.to_vec(),
            labels: labels.to_vec(),
            amount,
        };
        if asks(self.world_mut(), id, &bx, wish) {
            return Ok(());
        }
        let add = |p: [f32; 2]| clamp_position([p[0] + amount[0], p[1] + amount[1]]);
        for c in bx
            .components
            .iter_mut()
            .filter(|c| components.contains(&c.id))
        {
            c.position = add(c.position);
        }
        for &k in io {
            let n = bx.io_mut(k);
            n.position = add(n.position);
        }
        for l in bx.labels.iter_mut().filter(|l| labels.contains(&l.id)) {
            l.position = add(l.position);
        }
        store_box(self.world_mut(), e, bx);
        Ok(())
    }

    /// Makes a wire between two ends (§6.1) with wire prefab `prefab`
    /// (identifier). Returns the wire id.
    pub fn circuit_box_add_wire(&mut self, id: EntityId, a: End, b: End, prefab: &str) -> R<u16> {
        let world = self.world_mut();
        let (e, mut bx) = get_box(world, id)?;
        if bx.is_locked() {
            return Err(CircuitBoxError::Locked);
        }
        let prefab_index = world
            .resource::<WiringLibrary>()
            .by_identifier
            .get(&prefab.to_lowercase())
            .copied()
            .ok_or_else(|| CircuitBoxError::UnknownPrefab(prefab.to_owned()))?;
        let ra = resolve_end(world, &bx, id, &a).ok_or(CircuitBoxError::UnknownEnd)?;
        let rb = resolve_end(world, &bx, id, &b).ok_or(CircuitBoxError::UnknownEnd)?;
        if ra.2 == rb.2 || ra.1 == rb.1 {
            return Err(CircuitBoxError::Roles);
        }
        if let (End::Component { id: x, .. }, End::Component { id: y, .. }) = (&a, &b)
            && x == y
        {
            return Err(CircuitBoxError::SameComponent);
        }
        let full = |end: &End, c| {
            matches!(end, End::Component { .. }) && world.resource::<PowerNet>().connection_full(c)
        };
        if (full(&a, ra.1) && !matches!(b, End::Pin(_)))
            || (full(&b, rb.1) && !matches!(a, End::Pin(_)))
        {
            return Err(CircuitBoxError::NoWireSlot);
        }
        let wish = BoxRequest::AddWire {
            a: a.clone(),
            b: b.clone(),
            prefab: prefab.to_owned(),
        };
        if asks(world, id, &bx, wish) {
            return Ok(limits::NO_ID);
        }
        let (from, to) = if ra.2 { (a, b) } else { (b, a) };
        let wire_id = free_id(bx.wires.iter().map(|w| w.id)).ok_or(CircuitBoxError::NoFreeId)?;
        let identifier = world.resource::<WiringLibrary>().prefabs[&prefab_index]
            .identifier
            .clone();
        let mut wire = BoxWire {
            id: wire_id,
            from,
            to,
            backing: None,
            prefab: identifier,
        };
        let external = matches!(wire.from, End::Pin(_)) || matches!(wire.to, End::Pin(_));
        if !external {
            // User decision (§17 item 2): no wire when the wire container
            // cannot take it.
            let inv = container_inv(world, id, bx.wire_container)
                .ok_or(CircuitBoxError::ContainerFull)?;
            if !fits(world, inv, prefab_index) {
                return Err(CircuitBoxError::ContainerFull);
            }
            let (sub, at) = box_place(world, id);
            let (_, item) = spawn_wired(world, prefab_index, sub, at, Some(inv))
                .ok_or(CircuitBoxError::ContainerFull)?;
            wire.backing = Some(item);
            connect_backing(world, &bx, id, &wire, item);
        }
        bx.wires.push(wire);
        store_box(world, e, bx);
        Ok(wire_id)
    }

    /// Removes wires (§6.3).
    pub fn circuit_box_remove_wires(&mut self, id: EntityId, ids: &[u16]) -> R<()> {
        let world = self.world_mut();
        let (e, mut bx) = get_box(world, id)?;
        if bx.is_locked() {
            return Err(CircuitBoxError::Locked);
        }
        if asks(world, id, &bx, BoxRequest::RemoveWires(ids.to_vec())) {
            return Ok(());
        }
        remove_wires(world, &mut bx, ids);
        store_box(world, e, bx);
        Ok(())
    }

    /// Adds a label at `position` with colour `color` (§7.1). Returns its id.
    pub fn circuit_box_add_label(
        &mut self,
        id: EntityId,
        position: [f32; 2],
        color: [u8; 4],
    ) -> R<u16> {
        let (e, mut bx) = get_box(self.world(), id)?;
        if bx.is_locked() {
            return Err(CircuitBoxError::Locked);
        }
        let wish = BoxRequest::AddLabel { position, color };
        if asks(self.world_mut(), id, &bx, wish) {
            return Ok(limits::NO_ID);
        }
        let label = free_id(bx.labels.iter().map(|l| l.id)).ok_or(CircuitBoxError::NoFreeId)?;
        bx.labels.push(BoxLabel {
            id: label,
            color,
            position,
            size: limits::LABEL_SIZE,
            header: "label".into(),
            body: String::new(),
        });
        store_box(self.world_mut(), e, bx);
        Ok(label)
    }

    /// Edits a label's colour (alpha kept), header and body (§7.1).
    pub fn circuit_box_edit_label(
        &mut self,
        id: EntityId,
        label: u16,
        color: [u8; 3],
        header: &str,
        body: &str,
    ) -> R<()> {
        let (e, mut bx) = get_box(self.world(), id)?;
        if bx.is_locked() {
            return Err(CircuitBoxError::Locked);
        }
        let wish = BoxRequest::EditLabel {
            label,
            color,
            header: header.to_owned(),
            body: body.to_owned(),
        };
        if asks(self.world_mut(), id, &bx, wish) {
            return Ok(());
        }
        if let Some(l) = bx.labels.iter_mut().find(|l| l.id == label) {
            l.color = [color[0], color[1], color[2], l.color[3]];
            l.header = header.chars().take(limits::LABEL_TEXT).collect();
            l.body = body.chars().take(limits::LABEL_TEXT).collect();
        }
        store_box(self.world_mut(), e, bx);
        Ok(())
    }

    /// Resizes a label (§7.1): size clamped to the minimum.
    pub fn circuit_box_resize_label(
        &mut self,
        id: EntityId,
        label: u16,
        position: [f32; 2],
        size: [f32; 2],
    ) -> R<()> {
        let (e, mut bx) = get_box(self.world(), id)?;
        if bx.is_locked() {
            return Err(CircuitBoxError::Locked);
        }
        let wish = BoxRequest::ResizeLabel {
            label,
            position,
            size,
        };
        if asks(self.world_mut(), id, &bx, wish) {
            return Ok(());
        }
        if let Some(l) = bx.labels.iter_mut().find(|l| l.id == label) {
            l.position = position;
            l.size = [
                size[0].max(limits::LABEL_MIN[0]),
                size[1].max(limits::LABEL_MIN[1]),
            ];
        }
        store_box(self.world_mut(), e, bx);
        Ok(())
    }

    /// Removes labels (§7.1).
    pub fn circuit_box_remove_labels(&mut self, id: EntityId, ids: &[u16]) -> R<()> {
        let (e, mut bx) = get_box(self.world(), id)?;
        if bx.is_locked() {
            return Err(CircuitBoxError::Locked);
        }
        let wish = BoxRequest::RemoveLabels(ids.to_vec());
        if asks(self.world_mut(), id, &bx, wish) {
            return Ok(());
        }
        bx.labels.retain(|l| !ids.contains(&l.id));
        store_box(self.world_mut(), e, bx);
        Ok(())
    }

    /// Applies pin label overrides of a node (§7.2): any value longer than
    /// 32 characters rejects the set; a blank value removes the override.
    pub fn circuit_box_rename_pins(
        &mut self,
        id: EntityId,
        kind: IoKind,
        set: &[(String, String)],
    ) -> R<()> {
        let (e, mut bx) = get_box(self.world(), id)?;
        if bx.is_locked() {
            return Err(CircuitBoxError::Locked);
        }
        if set
            .iter()
            .any(|(_, v)| v.chars().count() > limits::OVERRIDE_TEXT)
        {
            return Err(CircuitBoxError::LabelTooLong);
        }
        let wish = BoxRequest::RenamePins {
            node: kind,
            names: set.to_vec(),
        };
        if asks(self.world_mut(), id, &bx, wish) {
            return Ok(());
        }
        let node = bx.io_mut(kind);
        for (name, value) in set {
            node.overrides.retain(|(n, _)| n != name);
            if !value.trim().is_empty() {
                node.overrides.push((name.clone(), value.clone()));
            }
        }
        apply_overrides(self.world_mut(), id, &bx);
        store_box(self.world_mut(), e, bx);
        Ok(())
    }
}

/// Removes wires from a box (§6.3); backing items are removed.
fn remove_wires(world: &mut World, bx: &mut CircuitBox, ids: &[u16]) {
    let gone: Vec<BoxWire> = bx
        .wires
        .iter()
        .filter(|w| ids.contains(&w.id))
        .cloned()
        .collect();
    bx.wires.retain(|w| !ids.contains(&w.id));
    for w in gone {
        if let Some(b) = w.backing {
            despawn_wired(world, b);
        }
    }
}

/// Refunds a used resource to the remover's inventory or at the box
/// (§5.2).
fn refund(world: &mut World, character: Option<EntityId>, id: EntityId, resource: &str) {
    let Some(prefab) = world
        .resource::<WiringLibrary>()
        .by_identifier
        .get(&resource.to_lowercase())
        .copied()
    else {
        return;
    };
    let (sub, at) = box_place(world, id);
    let inv = character.and_then(|c| world.get_resource::<Inventories>()?.character_inventory(c));
    if let Some(inv) = inv
        && spawn_wired(world, prefab, sub, at, Some(inv)).is_some()
    {
        return;
    }
    spawn_item(world, prefab, Place::World { position: at, sub });
}
