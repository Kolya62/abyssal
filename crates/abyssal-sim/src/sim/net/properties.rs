// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Properties of items and their components that go by their names: what a player changes (the
//! channel of a radio, where a window hangs), what a client may change, what a server tells.
//!
//! Rules: `docs/specs/net-client-simulation.md` ("Properties"), `docs/specs/net-entity-events.md`
//! §9.3.

use abyssal_content::prefabs::editable::{
    self, Condition, EditMark, Place, Property, PropertyValue,
};
use abyssal_core::collections::HashMap;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::{NetAction, NetRole, actions};
use crate::EntityId;
use crate::sim::effects::props::{self, Value};
use crate::sim::effects::target::Target;
use crate::sim::inventory::{Inventories, Placements};
use crate::sim::items::RuntimePrefabs;
use crate::sim::misc_items::furnishing::Blueprint;
use crate::sim::misc_items::{MiscKind, MiscParts};
use crate::sim::signals::logic::{Logic, LogicParts};
use crate::sim::wiring::circuit_box::CircuitBox;
use crate::sim::{EntityIndex, GameId, ItemRef, Simulation};

/// Where a window of an item hangs, and that it stays there: only the interface looks at them.
const WINDOW: [&str; 2] = ["guiframeoffset", "lockguiframeposition"];

type Key = (Entity, Option<usize>, &'static str);

/// What has been changed by name during the round.
#[derive(Resource, Debug, Default)]
pub(crate) struct Edited(HashMap<Key, (&'static Property, PropertyValue)>);

impl Edited {
    /// The changed properties of a component that are saved: name and text.
    pub(crate) fn saved(&self, item: Entity, component: usize) -> Vec<(&'static str, String)> {
        let own = self.0.iter().filter(|((e, k, _), (property, _))| {
            *e == item && *k == Some(component) && property.saved
        });
        let mut all: Vec<_> = own.map(|(k, (p, value))| (k.2, p.text(value))).collect();
        all.sort_unstable();
        all
    }
}

fn entity(world: &World, item: EntityId) -> Option<Entity> {
    world.get_resource::<EntityIndex>()?.get(item)
}

/// The element names of an item's components in lower case.
fn kinds(world: &World, e: Entity) -> Option<Vec<String>> {
    let prefab = world.get::<ItemRef>(e)?.prefab;
    let prefab = world.get_resource::<RuntimePrefabs>()?.0.get(prefab)?;
    let names = prefab.components.iter();
    Some(names.map(|c| c.name.to_ascii_lowercase()).collect())
}

/// Whether somebody has to hear of a change by name: the clients of a server, or the server of a
/// client whose player makes it.
fn matters(world: &World) -> bool {
    actions::tells(world) || actions::asks(world)
}

fn to_value(property: &Property, value: &PropertyValue) -> Option<Value> {
    Some(match value {
        PropertyValue::Text(t) => Value::Text(t.clone()),
        PropertyValue::Float(v) => Value::Float(*v),
        PropertyValue::Int(v) => Value::Int(*v),
        PropertyValue::Bool(v) => Value::Bool(*v),
        PropertyValue::Color(c) => Value::Color(*c),
        PropertyValue::Vec2(v) => Value::Vec2(*v),
        PropertyValue::Enum(_) => Value::Text(property.text(value)),
        PropertyValue::Point(_) | PropertyValue::List(_) => return None,
    })
}

fn of_value(property: &Property, value: Value) -> Option<PropertyValue> {
    let text = match value {
        Value::Text(t) => t,
        Value::Float(v) => abyssal_xml::format::float_s(v),
        Value::Int(v) => v.to_string(),
        Value::Bool(v) => abyssal_xml::format::bool_s(v).to_owned(),
        Value::Color([r, g, b, a]) => format!("{r},{g},{b},{a}"),
        Value::Vec2([x, y]) => format!("{x},{y}"),
        Value::Null => return None,
    };
    property.value.parse(&text)
}

fn is_number(value: &PropertyValue) -> bool {
    match value {
        PropertyValue::Float(v) => v.is_finite(),
        PropertyValue::Vec2(v) => v.iter().all(|v| v.is_finite()),
        _ => true,
    }
}

fn set_component(
    world: &mut World,
    e: Entity,
    k: usize,
    property: &Property,
    value: &PropertyValue,
) -> bool {
    let name = property.name.to_ascii_lowercase();
    let name = name.as_str();
    let text = property.text(value);
    if let Some(mut parts) = world.get_mut::<LogicParts>(e)
        && let Some(slot) = parts.0.iter_mut().find(|s| s.component == k)
    {
        if let (Logic::Light(light), "lightcolor", PropertyValue::Color(c)) =
            (&mut slot.kind, name, value)
        {
            light.color = *c;
            return true;
        }
        if slot.change(name, &text) {
            return true;
        }
    }
    if let Some(mut parts) = world.get_mut::<MiscParts>(e)
        && let Some(slot) = parts.0.iter_mut().find(|s| s.component == k)
        && let MiscKind::Label(label) = &mut slot.kind
    {
        match (name, value) {
            ("text", PropertyValue::Text(t)) => {
                label.set_text(t);
                return true;
            }
            ("textcolor", PropertyValue::Color(c)) => {
                label.color = *c;
                label.version += 1;
                return true;
            }
            _ => {}
        }
    }
    if WINDOW.contains(&name) {
        return true;
    }
    let (Some(value), Ok(component)) = (to_value(property, value), u16::try_from(k)) else {
        return false;
    };
    props::write(world, Target::Component(e, component), name, value).is_ok()
}

impl Simulation {
    /// The property of a component, or of the item itself, by its name.
    #[must_use]
    pub fn net_property_place(
        &self,
        item: EntityId,
        component: Option<usize>,
        name: &str,
    ) -> Option<Place> {
        let world = self.world();
        editable::of(&kinds(world, entity(world, item)?)?, component, name)
    }

    /// The value of a property; `None`: nobody knows it here.
    #[must_use]
    pub fn net_property(&self, item: EntityId, place: Place) -> Option<PropertyValue> {
        let world = self.world();
        let e = entity(world, item)?;
        let (component, property) = place;
        let name = property.name.to_ascii_lowercase();
        let edited = || {
            let all = &world.get_resource::<Edited>()?.0;
            let (_, value) = all.get(&(e, component, property.name))?;
            Some(value.clone())
        };
        let Some(k) = component else {
            return match name.as_str() {
                "tags" => {
                    let tags = &world.get_resource::<Placements>()?.0.get(&item)?.tags;
                    Some(PropertyValue::Text(tags.join(",")))
                }
                "spritedepth" => Some(PropertyValue::Float(self.net_sprite_depth(item))),
                _ => {
                    let own = props::read(world, Target::Item(e), &name);
                    edited().or_else(|| of_value(property, own?))
                }
            };
        };
        // What signals and players change is read as it is now.
        let live = { self.live_components(item).into_iter() }.find(|c| c.component == k);
        let live = live.and_then(|c| {
            let mut all = c.attributes.into_iter();
            all.find(|a| a.name.eq_ignore_ascii_case(property.name))
        });
        let live = live.and_then(|a| property.value.parse(&a.value));
        live.or_else(edited)
            .or_else(|| {
                let target = Target::Component(e, u16::try_from(k).ok()?);
                of_value(property, props::read(world, target, &name)?)
            })
            .or_else(|| {
                let prefab = world.get::<ItemRef>(e)?.prefab;
                let prefab = world.get_resource::<RuntimePrefabs>()?.0.get(prefab)?;
                let text = prefab.components.get(k)?.element.attr(&name)?;
                property.value.parse(text)
            })
    }

    /// Changes a property. Returns whether the simulation does anything with it; the value is kept
    /// in any case.
    pub fn net_set_property(
        &mut self,
        item: EntityId,
        place: Place,
        value: &PropertyValue,
    ) -> bool {
        let (component, property) = place;
        if !is_number(value) {
            return false;
        }
        let value = property.fit(value.clone());
        let name = property.name.to_ascii_lowercase();
        let Some(e) = entity(self.world(), item) else {
            return false;
        };
        if component.is_none()
            && name == "condition"
            && let PropertyValue::Float(condition) = value
        {
            self.set_item_condition(item, condition);
            return true;
        }
        let world = self.world_mut();
        let converted = to_value(property, &value);
        let mut all = world.get_resource_or_insert_with(Edited::default);
        let edited = (property, value.clone());
        all.0.insert((e, component, property.name), edited);
        if let Some(k) = component {
            return set_component(world, e, k, property, &value);
        }
        if name == "spritedepth"
            && let PropertyValue::Float(depth) = value
            && let Some(mut b) = world.get_mut::<Blueprint>(e)
        {
            b.depth = depth;
            return true;
        }
        converted.is_some_and(|v| props::write(world, Target::Item(e), &name, v).is_ok())
    }

    /// The player, or the game itself, changes a property that others have to hear of.
    pub fn edit_property(
        &mut self,
        item: EntityId,
        component: Option<usize>,
        name: &str,
        value: &PropertyValue,
    ) -> bool {
        let Some(place) = self.net_property_place(item, component, name) else {
            return false;
        };
        let used = self.net_set_property(item, place, value);
        note_property(self.world_mut(), item, component, place.1.name);
        used
    }

    /// The clients shall hear what a property is now.
    pub fn net_tell_property(&mut self, item: EntityId, (component, property): Place) {
        note_property(self.world_mut(), item, component, property.name);
    }

    /// Where a window of an item was moved to (px), and whether it was fixed there; `None`: nobody
    /// has done that in this round.
    #[must_use]
    pub fn window_place(
        &self,
        item: EntityId,
        component: usize,
    ) -> (Option<[i32; 2]>, Option<bool>) {
        let world = self.world();
        let all = world.get_resource::<Edited>();
        let (Some(all), Some(e)) = (all, entity(world, item)) else {
            return (None, None);
        };
        let get = |name| all.0.get(&(e, Some(component), name)).map(|(_, v)| v);
        let offset = match get("GuiFrameOffset") {
            Some(PropertyValue::Point(at)) => Some(*at),
            _ => None,
        };
        let locked = match get("LockGuiFramePosition") {
            Some(PropertyValue::Bool(on)) => Some(*on),
            _ => None,
        };
        (offset, locked)
    }

    /// Whether a character gets at the properties of an item: it could use the item, or the item is
    /// in a circuit box that it could use and that is not locked.
    #[must_use]
    pub fn net_may_edit(&self, who: EntityId, item: EntityId) -> bool {
        let world = self.world();
        let container = world
            .get_resource::<Inventories>()
            .and_then(|s| s.container_of(item));
        let boxed = container.and_then(|c| {
            let bx = world.get::<CircuitBox>(entity(world, c)?)?;
            Some((c, bx.is_locked()))
        });
        match boxed {
            Some((bx, locked)) if self.can_interact_with(who, bx).is_some() => !locked,
            _ => self.can_interact_with(who, item).is_some(),
        }
    }

    /// Whether a property can be changed during a round now. `links`: the server allows linking
    /// radios to the chat.
    #[must_use]
    pub fn net_editable(&self, item: EntityId, place: Place, links: bool) -> bool {
        let (component, property) = place;
        let allowed = |component| {
            let own = self.net_property_place(item, component, "AllowInGameEditing");
            let own = own.and_then(|place| self.net_property(item, place));
            own != Some(PropertyValue::Bool(false))
        };
        let condition = match property.mark {
            EditMark::InGame => true,
            EditMark::Editor | EditMark::EditorsWhen => false,
            EditMark::When(condition) => {
                let world = self.world();
                let kinds = entity(world, item).and_then(|e| kinds(world, e));
                let kinds = kinds.unwrap_or_default();
                let panel = kinds.iter().any(|k| k == "connectionpanel");
                match condition {
                    Condition::Server => {
                        world.get_resource::<NetRole>().copied() == Some(NetRole::Server)
                    }
                    Condition::HasPanel => panel,
                    Condition::ToggleController => {
                        let controller = kinds.iter().position(|k| k == "controller");
                        let toggle = controller
                            .and_then(|k| self.net_property_place(item, Some(k), "IsToggle"))
                            .and_then(|place| self.net_property(item, place));
                        panel && toggle == Some(PropertyValue::Bool(true))
                    }
                    Condition::LinksToChat => links,
                }
            }
        };
        condition && (component.is_none() || allowed(component))
    }

    /// The properties of an item that can be changed during a round and are not as those of every
    /// new one: whoever makes the item anew does not know them.
    #[must_use]
    pub fn net_own_properties(&self, item: EntityId) -> Vec<Place> {
        let world = self.world();
        let Some(e) = entity(world, item) else {
            return Vec::new();
        };
        let prefab = world.get::<ItemRef>(e).map(|r| r.prefab);
        let prefab = prefab.and_then(|k| world.get_resource::<RuntimePrefabs>()?.0.get(k));
        let (Some(prefab), Some(kinds)) = (prefab, kinds(world, e)) else {
            return Vec::new();
        };
        let mut own = Vec::new();
        for component in self.live_components(item) {
            let k = component.component;
            for attribute in &component.attributes {
                let place = editable::of(&kinds, Some(k), &attribute.name);
                let Some(place) = place.filter(|(_, p)| p.mark == EditMark::InGame) else {
                    continue;
                };
                let usual = { prefab.components.get(k) }.and_then(|c| c.element.attr(place.1.name));
                let usual = place.1.value.parse(usual.unwrap_or(attribute.default));
                if place.1.value.parse(&attribute.value) != usual {
                    own.push(place);
                }
            }
        }
        own
    }

    /// Whether an item hangs or lies mirrored: horizontally, vertically.
    #[must_use]
    pub fn net_mirrored(&self, item: EntityId) -> [bool; 2] {
        let all = self.world().get_resource::<Placements>();
        let place = all.and_then(|all| all.0.get(&item));
        place.map_or([false; 2], |p| p.flipped)
    }

    /// The server says whether an item is mirrored.
    pub fn net_mirror(&mut self, item: EntityId, mirrored: [bool; 2]) {
        let mut all = self.world_mut().get_resource_mut::<Placements>();
        if let Some(p) = all.as_mut().and_then(|all| all.0.get_mut(&item)) {
            p.flipped = mirrored;
        }
    }
}

/// Notes a changed property for the network layer, if anybody has to hear of it.
pub(crate) fn note_property(
    world: &mut World,
    item: EntityId,
    component: Option<usize>,
    property: &'static str,
) {
    if matters(world) {
        let changed = NetAction::Property {
            item,
            component,
            property,
        };
        actions::note(world, changed);
    }
}

/// Clients hear of the new tags of an item.
pub(crate) fn note_tags(world: &mut World, item: Entity) {
    if actions::tells(world)
        && let Some(id) = world.get::<GameId>(item).map(|g| g.0)
    {
        note_property(world, id, None, "Tags");
    }
}
