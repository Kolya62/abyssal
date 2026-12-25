// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Items that are carried, put up, shot, planted: their state as the network reads it and as a
//! server tells it.
//!
//! Rules: `docs/specs/net-client-simulation.md` ("Item components").

use abyssal_physics::{BodyHandle, Vec2};
use bevy_ecs::prelude::{Component, Entity};

use super::machines::{character, entity, entity_of, stop_picks};
use crate::EntityId;
use crate::physics::SIM_TO_DISPLAY;
use crate::sim::ballast_flora::Foliage;
use crate::sim::characters::health::AfflictionRegistry;
use crate::sim::effects::{Target, Value, props};
use crate::sim::gardening::{self, Plant, Planter, vines};
use crate::sim::interaction::{self, InteractionEvent, Interactor, ItemInteract};
use crate::sim::inventory::with_world_inventories;
use crate::sim::items::RuntimePrefabs;
use crate::sim::level_items::{self, LevelResource};
use crate::sim::misc_items::furnishing::Blueprint;
use crate::sim::misc_items::{self, MiscKind, MiscParts, gun_panel::GunPanel};
use crate::sim::ropes::{self, Rope, RopeSource};
use crate::sim::scanner::Scanner;
use crate::sim::weapons::projectile::{self, Contacted, Launch, ToldStick};
use crate::sim::weapons::{self, Weapon, hold};
use crate::sim::{
    ItemRef, Physics, Ragdoll, Simulation, StructureRef, genetics, item_bodies, occupant,
};

/// The outfit variant a server gave a piece of clothing.
// The simulation itself does not tell variants apart yet; a server that forwards the state must.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClothingVariant(pub u8);

/// What a projectile sticks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StuckTo {
    /// A wall, and the index of its body.
    Wall(EntityId, usize),
    /// A limb of a character.
    Limb(EntityId, usize),
    /// A character's collider.
    Character(EntityId),
    /// An item.
    Item(EntityId),
    /// A submarine.
    Submarine(EntityId),
    /// Something without a name here, such as the level.
    Other,
}

/// Where a projectile sticks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stuck {
    /// The submarine it is in.
    pub submarine: Option<EntityId>,
    /// The hull it is in.
    pub hull: Option<EntityId>,
    /// Where (sim units, in the coordinates of the submarine).
    pub position: [f32; 2],
    /// The axis it is stuck along.
    pub axis: [f32; 2],
    /// To what.
    pub to: StuckTo,
}

/// The near end of a rope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RopeEnd {
    /// An item.
    Item(EntityId),
    /// A limb of a character.
    Limb(EntityId, usize),
}

/// A vine as the network tells it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ToldVine {
    /// The tile type (the sides it reaches).
    pub kind: u8,
    /// The flower.
    pub flower: Foliage,
    /// The leaf.
    pub leaf: Foliage,
    /// Where it is, in tiles from the root.
    pub tile: [i8; 2],
}

impl Simulation {
    /// Whether an item can be put on walls, and has a body that would hang there.
    #[must_use]
    pub fn net_attachable(&self, item: Entity) -> bool {
        let world = self.world();
        hold::holdable_def(world, item).is_some_and(|d| d.attach.attachable)
            && world
                .get::<ItemRef>(item)
                .and_then(|r| {
                    let library = world.get_resource::<weapons::WeaponLibrary>()?;
                    Some(library.facts.get(r.prefab)?.body.is_some())
                })
                .unwrap_or(false)
    }

    /// Whether an item hangs on a wall.
    #[must_use]
    pub fn net_attached(&self, item: Entity) -> bool {
        let i = self.world().get::<ItemInteract>(item);
        i.is_some_and(|i| i.attached)
    }

    /// An item hangs on a wall, or does not. `position` is in sim units in the coordinates of
    /// `submarine`.
    pub fn told_attachment(
        &mut self,
        item: EntityId,
        component: usize,
        attached: bool,
        position: [f32; 2],
        submarine: Option<EntityId>,
        by: Option<EntityId>,
    ) {
        let sub = submarine.and_then(|s| self.net_submarine(s));
        let world = self.world_mut();
        let Some(e) = entity(world, item) else {
            return;
        };
        if !position.iter().all(|v| v.is_finite()) {
            return;
        }
        let now = world.get::<ItemInteract>(e).is_some_and(|i| i.attached);
        match (attached, now) {
            (true, false) => {
                with_world_inventories(world, |s, f| s.drop_item(f, item, None, false, true));
                let at = weapons::to_world(world, sub, Vec2::new(position[0], position[1]));
                let own = world.get::<crate::sim::SubIndex>(e).map(|s| s.0);
                match sub.or(own) {
                    Some(sub) => hold::attach::attach_in(world, e, at, sub),
                    None => hold::attach::attach_at(world, e, at),
                }
                let used = InteractionEvent::Used {
                    character: character(world, by),
                    item: e,
                    component,
                    secondary: false,
                    dt: crate::sim::STEP as f32,
                    delete: false,
                };
                interaction::emit(world, used);
            }
            (false, true) => {
                self.detach_wires(item);
                let world = self.world_mut();
                level_items::detach(world, e);
                item_bodies::ensure_body(world, item, None, 0.0);
            }
            // Where a loose item is, its position updates tell.
            _ => {}
        }
    }

    /// The component by which an item is held and put up.
    #[must_use]
    pub fn net_holdable(&self, item: EntityId) -> Option<usize> {
        let world = self.world();
        Some(hold::holdable_def(world, entity(world, item)?)?.component)
    }

    /// The draw depth of an item: the one its player chose, or its own.
    #[must_use]
    pub fn net_sprite_depth(&self, item: EntityId) -> f32 {
        let world = self.world();
        let Some(e) = entity(world, item) else {
            return 0.0;
        };
        if let Some(b) = world.get::<Blueprint>(e) {
            return b.depth;
        }
        match props::read(world, Target::Item(e), "spritedepth") {
            Some(Value::Float(d)) => d,
            _ => 0.0,
        }
    }

    /// Whether an item will be put up mirrored.
    #[must_use]
    pub fn net_flipped(&self, item: EntityId) -> bool {
        let world = self.world();
        entity(world, item)
            .and_then(|e| world.get::<Blueprint>(e))
            .is_some_and(|b| b.mirrored)
    }

    /// A client's character puts the item in its hands on a wall: `position` in sim units in the
    /// coordinates of the character's submarine. Returns false when it cannot be there.
    pub fn net_attach(
        &mut self,
        item: EntityId,
        who: EntityId,
        position: [f32; 2],
        depth: f32,
        flipped: bool,
    ) -> bool {
        let world = self.world_mut();
        let (Some(e), Some(c)) = (entity(world, item), character(world, Some(who))) else {
            return false;
        };
        let Some(def) = hold::holdable_def(world, e).map(|d| d.attach) else {
            return false;
        };
        let hangs = world.get::<ItemInteract>(e).is_some_and(|i| i.attached);
        let position = Vec2::new(position[0], position[1]);
        if !def.attachable || hangs || !position.is_valid() {
            return false;
        }
        let stands = world.get::<Ragdoll>(c).and_then(|rd| {
            let physics = &world.get_resource::<Physics>()?.0;
            let body = physics.solver().body(rd.collider()?.body)?;
            Some((rd.sub, body.position()))
        });
        let Some((space, from)) = stands else {
            return false;
        };
        let mut off = weapons::scale(position - from, SIM_TO_DISPLAY);
        if def.attaches_to_floor && off.y < 0.0 {
            // It may stand as far below as the floor was looked for.
            off.y = (off.y + hold::attach::FLOOR_RAY).min(0.0);
        }
        // Matches original behaviour: a margin, only to stop what is obviously too far.
        if off.length() > hold::attach::MAX_ATTACH * 1.5 {
            tracing::warn!(
                "character {}: item {} is put up too far away",
                who.0,
                item.0
            );
            return false;
        }
        if let Some(mut b) = world.get_mut::<Blueprint>(e) {
            if def.depth_editing && depth.is_finite() {
                b.depth = depth.clamp(def.min_sprite_depth, def.max_sprite_depth);
            }
            if def.flipping {
                b.mirrored = flipped;
            }
        }
        let at = weapons::to_world(world, space, position);
        hold::attach::put_up(world, c, e, at)
    }

    /// The link tool in the hands of a character (Home & Harbor), and its component.
    #[must_use]
    pub fn net_link_tool(&self, who: EntityId) -> Option<(EntityId, usize)> {
        let world = self.world();
        let c = entity(world, who)?;
        crate::sim::ai::items::held(world, c)
            .into_iter()
            .find_map(|e| {
                let k = self.net_component_named(e, "linktoolcomponent")?;
                Some((self.net_id(e)?, k))
            })
    }

    /// A client's character links two devices with the tool in its hands, or unlinks them.
    pub fn net_link(&mut self, who: EntityId, first: EntityId, second: EntityId, unlink: bool) {
        let linked = self.net_entity(first).is_some_and(|a| {
            let i = self.world().get::<ItemInteract>(a);
            i.is_some_and(|i| {
                self.net_entity(second)
                    .is_some_and(|b| i.links.contains(&b))
            })
        });
        if linked != unlink {
            return;
        }
        if let Err(why) = self.link_items(who, first, second) {
            tracing::debug!("character {}: no link: {why:?}", who.0);
        }
    }

    /// The first component of that name (lower case) in an item's prefab.
    #[must_use]
    pub fn net_component_named(&self, item: Entity, name: &str) -> Option<usize> {
        let world = self.world();
        let prefab = world.get::<ItemRef>(item)?.prefab;
        let prefabs = world.get_resource::<RuntimePrefabs>()?;
        let mut all = prefabs.0.get(prefab)?.components.iter();
        all.position(|c| c.name.eq_ignore_ascii_case(name))
    }

    /// A yes-or-no attribute of a component in an item's prefab; `false` without it.
    #[must_use]
    pub fn net_component_flag(&self, item: Entity, component: usize, name: &str) -> bool {
        let world = self.world();
        let flag = || {
            let prefab = world.get::<ItemRef>(item)?.prefab;
            let prefabs = world.get_resource::<RuntimePrefabs>()?;
            let c = prefabs.0.get(prefab)?.components.get(component)?;
            c.element
                .attr(name)
                .map(abyssal_xml::values::parse_serialized_bool)
        };
        flag().unwrap_or(false)
    }

    /// The wires of an item that leaves its wall come off it and fall.
    fn detach_wires(&mut self, item: EntityId) {
        let net = self.power();
        let connections = net
            .item_index(item)
            .map(|i| net.items()[i].connections.clone())
            .unwrap_or_default();
        let wires: Vec<EntityId> = connections
            .into_iter()
            .flat_map(|c| net.connection_wire_ids(c))
            .collect();
        for wire in wires {
            self.disconnect_wire_from(wire, item);
            self.drop_item(wire, None);
        }
    }

    /// The outfit variant of a piece of clothing.
    #[must_use]
    pub fn net_variant(&self, item: Entity) -> u8 {
        self.world().get::<ClothingVariant>(item).map_or(0, |v| v.0)
    }

    /// Sets the outfit variant of a piece of clothing.
    pub fn told_variant(&mut self, item: EntityId, variant: u8) {
        let world = self.world_mut();
        if let Some(e) = entity(world, item) {
            world.entity_mut(e).insert(ClothingVariant(variant));
        }
    }

    /// Whether an item is a projectile, and where it sticks.
    #[must_use]
    pub fn net_stuck(&self, item: Entity) -> Option<Option<Stuck>> {
        let world = self.world();
        let w = world.get::<Weapon>(item)?;
        let stick = w.projectile.as_ref()?.stick;
        let (Some(stick), Some(own)) = (stick, w.body) else {
            return Some(None);
        };
        let physics = &world.get_resource::<Physics>()?.0;
        let Some(body) = physics.solver().body(own.handle) else {
            return Some(None);
        };
        let to = self.stuck_to(stick.target, stick.entity);
        let (p, angle) = (body.position(), body.angle());
        Some(Some(Stuck {
            submarine: own.space.and_then(|s| self.net_submarine_id(s)),
            hull: crate::sim::effects::target::item_hull(world, item).and_then(|h| self.net_id(h)),
            position: [p.x, p.y],
            axis: [angle.cos(), angle.sin()],
            to,
        }))
    }

    fn stuck_to(&self, body: BodyHandle, what: Option<Entity>) -> StuckTo {
        let world = self.world();
        let physics = self.physics();
        let Some((e, id)) = what.and_then(|e| Some((e, self.net_id(e)?))) else {
            let sub = physics.submarine_of_body(body);
            return sub
                .and_then(|s| self.net_submarine_id(s))
                .map_or(StuckTo::Other, StuckTo::Submarine);
        };
        if let Some(rd) = world.get::<Ragdoll>(e) {
            let limb = rd.limbs.iter().position(|l| l.body == body);
            return limb.map_or(StuckTo::Character(id), |l| StuckTo::Limb(id, l));
        }
        if world.get::<StructureRef>(e).is_some() {
            let bodies = physics.wall_bodies(id);
            let part = bodies.iter().position(|&b| b == body);
            return StuckTo::Wall(id, part.unwrap_or(0));
        }
        StuckTo::Item(id)
    }

    /// A hand weapon shot a projectile.
    pub fn told_projectile_shot(&mut self, shot: &super::ProjectileShot) {
        let space = shot.submarine.and_then(|s| self.net_submarine(s));
        let world = self.world_mut();
        let Some(e) = entity(world, shot.item) else {
            return;
        };
        let finite = shot.position.iter().all(|v| v.is_finite()) && shot.rotation.is_finite();
        let Some(spares) = world.get_mut::<Weapon>(e).and_then(|mut w| {
            let damages_user = w.defs.defs.projectile.as_ref()?.damage_user;
            w.projectile.as_mut()?.spread_index = shot.spread;
            Some(!damages_user)
        }) else {
            return;
        };
        if !finite {
            return;
        }
        let user = character(world, shot.user);
        let ignored = match user.filter(|_| spares) {
            Some(u) => projectile::character_bodies(world, u),
            None => Vec::new(),
        };
        let position = Vec2::new(shot.position[0], shot.position[1]);
        let launch = Launch {
            user,
            launcher: None,
            space,
            position,
            rotation: shot.rotation,
            ignored,
            damage_multiplier: 1.0,
            extra_impulse: 0.0,
        };
        projectile::shoot(world, e, position, launch);
    }

    /// A projectile sticks to something, or to nothing.
    pub fn told_stuck(&mut self, item: EntityId, stuck: Option<Stuck>) {
        let at = stuck.map(|s| {
            let target = self.body_to_stick_to(s.to);
            if target.is_none() {
                tracing::debug!("item {}: nothing to stick to ({:?})", item.0, s.to);
            }
            ToldStick {
                space: s.submarine.and_then(|s| self.net_submarine(s)),
                position: Vec2::new(s.position[0], s.position[1]),
                axis: Vec2::new(s.axis[0], s.axis[1]),
                target,
            }
        });
        if at.is_some_and(|a| !a.position.is_valid() || !a.axis.is_valid()) {
            return;
        }
        let world = self.world_mut();
        if let Some(e) = entity(world, item).filter(|&e| world.get::<Weapon>(e).is_some()) {
            projectile::told_stuck(world, e, at);
        }
    }

    fn body_to_stick_to(&self, to: StuckTo) -> Option<(BodyHandle, Contacted)> {
        let world = self.world();
        let physics = self.physics();
        match to {
            StuckTo::Wall(id, part) => {
                let e = entity(world, id)?;
                let body = *physics.wall_bodies(id).get(part)?;
                Some((body, Contacted::Structure(e)))
            }
            StuckTo::Limb(id, limb) => {
                let e = character(world, Some(id))?;
                let body = world.get::<Ragdoll>(e)?.limbs.get(limb)?.body;
                Some((body, Contacted::Limb(e, limb)))
            }
            StuckTo::Character(id) => {
                let e = character(world, Some(id))?;
                let body = world.get::<Ragdoll>(e)?.collider()?.body;
                Some((body, Contacted::Collider(e)))
            }
            StuckTo::Item(id) => {
                let e = entity(world, id)?;
                let own = world.get::<Weapon>(e).and_then(|w| w.body);
                let body = own.map(|b| b.handle).or_else(|| physics.body(id))?;
                Some((body, Contacted::Item(e)))
            }
            StuckTo::Submarine(id) => {
                let sub = self.net_submarine(id)?;
                Some((physics.submarine_body(sub)?, Contacted::Submarine(sub)))
            }
            StuckTo::Other => None,
        }
    }

    /// The ends of a rope: the item at the far end and what is at the near one.
    #[must_use]
    pub fn net_rope(&self, rope: &Rope) -> (Option<EntityId>, Option<RopeEnd>) {
        let near = rope.source.and_then(|s| match s {
            RopeSource::Item(e) => Some(RopeEnd::Item(self.net_id(e)?)),
            RopeSource::Limb(c, i) => Some(RopeEnd::Limb(self.net_character_id(c)?, i)),
        });
        (rope.target.and_then(|t| self.net_id(t)), near)
    }

    /// The rope of an item is torn, or runs between these ends.
    pub fn told_rope(&mut self, item: EntityId, ends: Option<(Option<EntityId>, Option<RopeEnd>)>) {
        let world = self.world_mut();
        let Some(e) = entity(world, item) else {
            return;
        };
        let Some((target, near)) = ends else {
            ropes::set_snapped(world, e, true);
            return;
        };
        ropes::set_snapped(world, e, false);
        let source = near.and_then(|n| match n {
            RopeEnd::Item(id) => {
                let e = entity(world, id)?;
                // A wire number 0 is also what a character without a limb says.
                match world.get::<Ragdoll>(e) {
                    Some(_) => Some(RopeSource::Limb(e, 0)),
                    None => Some(RopeSource::Item(e)),
                }
            }
            RopeEnd::Limb(id, limb) => {
                let e = entity(world, id)?;
                match world.get::<Ragdoll>(e) {
                    Some(rd) => (limb < rd.limbs.len()).then_some(RopeSource::Limb(e, limb)),
                    None => Some(RopeSource::Item(e)),
                }
            }
        });
        let (Some(target), Some(source)) = (entity_of(world, target), source) else {
            return;
        };
        let same = world
            .get::<Rope>(target)
            .is_some_and(|r| r.active && !r.snapped && r.source == Some(source));
        if !same {
            ropes::attach(world, target, source);
        }
    }

    /// How long a level resource was cut (s) and whether that takes it off its wall.
    pub fn told_cutting(&mut self, item: EntityId, timer: f32) {
        let world = self.world_mut();
        let Some(e) = entity(world, item) else {
            return;
        };
        let Some(mut r) = world.get_mut::<LevelResource>(e) else {
            return;
        };
        r.timer = timer;
        if timer >= r.def.deattach_duration {
            level_items::detach(world, e);
        }
    }

    /// How long a scanner ran (s).
    pub fn told_scan(&mut self, item: EntityId, timer: f32) {
        let world = self.world_mut();
        if let Some(e) = entity(world, item)
            && let Some(mut s) = world.get_mut::<Scanner>(e)
        {
            s.timer = timer;
        }
    }

    /// Somebody works at a planter, or nobody does any more; then `done` tells whether the work
    /// was finished.
    pub fn told_planter_work(
        &mut self,
        item: EntityId,
        component: usize,
        picker: Option<EntityId>,
        done: bool,
    ) {
        if picker.is_some() {
            self.told_picker(item, component, picker);
            return;
        }
        let own = self.controlled();
        let world = self.world_mut();
        let Some(e) = entity(world, item) else {
            return;
        };
        let own = character(world, own).filter(|&c| {
            let pick = world.get::<Interactor>(c).and_then(|i| i.picking);
            pick.is_some_and(|p| p.item == e && p.component == component)
        });
        stop_picks(world, e, component);
        // The server has done the work; here only what goes with it is seen and heard.
        if let Some(own) = own.filter(|_| done) {
            interaction::apply_effects(
                world,
                e,
                Some(component),
                abyssal_content::status_effects::ActionType::OnPicked,
                Some(own),
                1.0,
                false,
            );
        }
        if let Some(mut p) = world.get_mut::<Planter>(e) {
            p.last_work_done = done;
        }
    }

    /// Vines of a plant from number `first` on, and its health as a fraction. With `grown` new
    /// ones are there in full.
    pub fn told_plant(
        &mut self,
        seed: EntityId,
        health: f32,
        told: Option<(usize, bool, &[ToldVine])>,
    ) {
        let world = self.world_mut();
        let Some(e) = entity(world, seed) else {
            return;
        };
        let Some(mut p) = world.get_mut::<Plant>(e) else {
            return;
        };
        let most = p.max_health();
        p.set_health(health * most);
        if let Some((first, grown, tiles)) = told {
            let size = p.props.tile_size as f32;
            for (i, t) in tiles.iter().enumerate() {
                let mut vine = vines::Vine::default();
                vine.position = [f32::from(t.tile[0]) * size, f32::from(t.tile[1]) * size];
                (vine.tile, vine.flower, vine.leaf) = (t.kind, t.flower, t.leaf);
                match p.vines.get_mut(first + i) {
                    Some(old) => {
                        vine.set_step(old.step);
                        *old = vine;
                    }
                    None => {
                        if grown {
                            vine.set_step(vines::GROWN);
                        }
                        p.vines.push(vine);
                    }
                }
            }
        }
        p.update_max_health();
        if let Some(planter) = gardening::planter_of(world, e) {
            gardening::planter::update_midpoint(world, planter);
        }
    }

    /// Whether a gene is tainted, and the affliction that the network tells of it.
    #[must_use]
    pub fn net_gene(&self, item: Entity) -> Option<(bool, u32)> {
        let (tainted, affliction) = genetics::shown_affliction(self.world(), item)?;
        let reg = self.world().get_resource::<AfflictionRegistry>();
        let uint = affliction.and_then(|a| Some(reg?.0.prefabs.get(a)?.uint_id));
        Some((tainted, uint.unwrap_or(0)))
    }

    /// A gene is tainted or not, and does this.
    pub fn told_gene(&mut self, item: EntityId, tainted: bool, affliction: u32) {
        let world = self.world_mut();
        if let Some(e) = entity(world, item) {
            let index = world
                .get_resource::<AfflictionRegistry>()
                .and_then(|r| r.0.index_by_uint(affliction));
            genetics::told(world, e, tainted, index);
        }
    }

    /// An item stands for this character.
    pub fn told_occupant(&mut self, item: EntityId, who: Option<EntityId>) {
        let world = self.world_mut();
        let Some(e) = entity(world, item) else {
            return;
        };
        match character(world, who) {
            Some(c) => occupant::link(world, e, c),
            None => occupant::unlink(world, e),
        }
    }

    /// A component of the kinds that `misc_items` keeps.
    #[must_use]
    pub fn net_misc(&self, item: Entity, component: usize) -> Option<&MiscKind> {
        let parts = self.world().get::<MiscParts>(item)?;
        let slot = parts.0.iter().find(|s| s.component == component)?;
        Some(&slot.kind)
    }

    /// The same, to change it.
    pub(crate) fn net_misc_mut(
        &mut self,
        item: EntityId,
        component: usize,
        change: impl FnOnce(&mut MiscKind),
    ) {
        let world = self.world_mut();
        if let Some(e) = entity(world, item)
            && let Some(mut parts) = world.get_mut::<MiscParts>(e)
            && let Some(slot) = parts.0.iter_mut().find(|s| s.component == component)
        {
            change(&mut slot.kind);
        }
    }

    /// The text of a label.
    pub fn told_label(&mut self, item: EntityId, component: usize, text: &str) {
        self.net_misc_mut(item, component, |k| {
            if let MiscKind::Label(l) = k {
                l.set_text(text);
            }
        });
    }

    /// How strong the fluctuating force of a trigger is now.
    pub fn told_fluctuation(&mut self, item: EntityId, component: usize, value: f32) {
        self.net_misc_mut(item, component, |k| {
            if let MiscKind::Trigger(t) = k {
                t.fluctuation = value;
            }
        });
    }

    /// A gun panel (Home & Harbor): where its knob points and whether its button is pressed.
    pub fn told_gun_panel(
        &mut self,
        item: EntityId,
        component: usize,
        rotation: Option<f32>,
        firing: bool,
    ) {
        self.net_misc_mut(item, component, |k| {
            if let MiscKind::GunPanel(p) = k {
                p.told(rotation, firing);
            }
        });
    }

    /// Who works a gun panel (Home & Harbor).
    pub fn set_gun_panel_user(&mut self, item: EntityId, component: usize, who: Option<EntityId>) {
        let who = entity_of(self.world(), who);
        self.net_misc_mut(item, component, |k| {
            if let MiscKind::GunPanel(p) = k {
                GunPanel::set_user(p, who);
            }
        });
    }

    /// A nest in a vent (Home & Harbor).
    pub fn told_nest(&mut self, item: EntityId, infested: bool, progress: f32) {
        let world = self.world_mut();
        if let Some(e) = entity(world, item) {
            misc_items::nest::told(world, e, infested, progress);
        }
    }

    /// A singularity (Home & Harbor): how strong it is and, when nothing holds it, how it moves.
    pub fn told_singularity(
        &mut self,
        item: EntityId,
        strength: f32,
        drift: Option<(f32, [f32; 2])>,
    ) {
        use misc_items::singularity;
        let world = self.world_mut();
        let Some(e) = entity(world, item) else {
            return;
        };
        singularity::hold(world, e, drift.is_none());
        singularity::set_strength(world, e, strength);
        if let Some((time, velocity)) = drift {
            singularity::set_drift(world, e, time, velocity);
        }
    }

    /// Two devices are linked, or not any more (Home & Harbor).
    pub fn told_link(&mut self, first: EntityId, second: EntityId, linked: bool) {
        let world = self.world_mut();
        if let (Some(a), Some(b)) = (entity(world, first), entity(world, second)) {
            misc_items::link_tool::set_link(world, a, b, linked, linked);
        }
    }
}
