// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a script can hold of the game.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use abyssal_content::damage_modifier::DamageModifier;
use abyssal_lua::{Arithmetic, Str};
use abyssal_sim::EntityId;
use abyssal_sim::sim::scripting::{self, Target};
use abyssal_xml::Element;
use bevy_ecs::prelude::{Entity, World};

use super::Value;
use super::enums::Enumeration;
use super::gui::Draft;
use crate::network::Message;
use crate::windows::WidgetId;

/// A point that everybody who holds it sees change, as scripts expect.
#[derive(Clone)]
pub struct Point(Arc<[AtomicU32; 2]>);

impl Point {
    /// A new point.
    #[must_use]
    pub fn new([x, y]: [f32; 2]) -> Self {
        Self(Arc::new([x, y].map(|v| AtomicU32::new(v.to_bits()))))
    }

    /// Where it is.
    #[must_use]
    pub fn get(&self) -> [f32; 2] {
        let read = |v: &AtomicU32| f32::from_bits(v.load(Ordering::Relaxed));
        [read(&self.0[0]), read(&self.0[1])]
    }

    /// Moves it.
    pub fn set(&self, to: [f32; 2]) {
        for (part, v) in self.0.iter().zip(to) {
            part.store(v.to_bits(), Ordering::Relaxed);
        }
    }
}

impl PartialEq for Point {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

impl std::fmt::Debug for Point {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.get().fmt(f)
    }
}

/// Something of the game in a script's hands.
#[derive(Debug, Clone, PartialEq)]
pub enum Thing {
    /// An item, a component, a character, a limb, a room or a structure.
    Target(Target),
    /// An opening between rooms.
    Gap(Entity),
    /// A submarine by its place in the round.
    Submarine(usize),
    /// `character.CharacterHealth`
    Health(Entity),
    /// `character.AnimController`
    Body(Entity),
    /// `character.Info`
    Info(Entity),
    /// `character.Info.Job`, also its prefab.
    Job(Entity),
    /// `character.Params`
    Params(Entity),
    /// The inventory of a character or an item.
    Inventory(EntityId),
    /// An affliction a character has, by its number.
    Affliction(Entity, u64),
    /// One that nobody has yet: its prefab and strength.
    NewAffliction(usize, f32),
    /// An affliction prefab.
    AfflictionPrefab(usize),
    /// An item prefab.
    ItemPrefab(usize),
    /// `character.Prefab`
    CharacterPrefab(Entity),
    /// A damage modifier of something worn.
    Modifier(Arc<DamageModifier>),
    /// An element of the content.
    Element(Arc<Element>),
    /// A name that ignores case.
    Identifier(Str),
    /// A text of the game (`TextManager.Get`).
    Text(Str),
    /// A control of a window.
    Widget(WidgetId),
    /// `widget.RectTransform`
    WidgetPlace(WidgetId),
    /// The font of a control.
    WidgetFont(WidgetId),
    /// What of a control is a control of its own in the original, and whose looks are the
    /// interface's own business here: the buttons of a number box, the list of a drop-down.
    Part(WidgetId),
    /// The place of a control that is not made yet.
    Draft(Arc<Draft>),
    /// A message for the scripts of the other side.
    Message(Message),
    /// A player on the server, by the number of their session.
    Client(u8),
    /// `client.Connection`
    Connection(u8),
    /// A value of an enumeration.
    Enum(&'static Enumeration, i32),
    /// A point or a direction.
    Vector(Point),
    /// x, y (the top), width, height.
    Rectangle([f32; 4]),
    /// Red, green, blue, alpha.
    Color([u8; 4]),
    /// What belongs to a type and to no single thing.
    Type(&'static str),
    /// A type Abyssal has nothing of yet: what is asked of it is reported.
    Unknown(Str),
    /// An enumeration that is only names: its values are identifiers.
    Names(&'static str),
    /// What an attack did: afflictions by prefab and strength, and the damage.
    AttackResult(Arc<(Vec<(usize, f32)>, f32)>),
    /// A collection of a type, looked up by name (`AfflictionPrefab.Prefabs`).
    Collection(&'static str),
    /// What a script can call, and whose it is.
    Method(Arc<(Self, &'static str)>),
}

impl From<Thing> for Value {
    fn from(thing: Thing) -> Self {
        Self::Object(thing)
    }
}

/// The point of a value, if it is one.
pub(super) fn vector(value: &Value) -> Option<[f32; 2]> {
    match value {
        Value::Object(Thing::Vector(v)) => Some(v.get()),
        _ => None,
    }
}

impl Thing {
    pub(super) fn item(entity: Entity) -> Self {
        Self::Target(Target::Item(entity))
    }

    pub(super) fn character(entity: Entity) -> Self {
        Self::Target(Target::Character(entity))
    }

    pub(super) fn point(at: [f32; 2]) -> Self {
        Self::Vector(Point::new(at))
    }

    pub(super) fn identifier(text: &str) -> Self {
        Self::Identifier(Str::new(text))
    }

    pub(super) fn method(&self, name: &'static str) -> Value {
        Value::Object(Self::Method(Arc::new((self.clone(), name))))
    }

    /// The name of its type in the original.
    pub(super) fn type_name(&self, world: &World) -> String {
        let name = match self {
            Self::Target(Target::Item(_)) => "Barotrauma.Item",
            Self::Target(Target::Component(e, k)) => {
                let name = scripting::component_name(world, *e, *k).unwrap_or_default();
                return format!("Barotrauma.Items.Components.{name}");
            }
            Self::Target(Target::Character(_)) => "Barotrauma.Character",
            Self::Target(Target::Limb(..)) => "Barotrauma.Limb",
            Self::Target(Target::Hull(_)) => "Barotrauma.Hull",
            Self::Target(Target::Structure(_)) => "Barotrauma.Structure",
            Self::Gap(_) => "Barotrauma.Gap",
            Self::Submarine(_) => "Barotrauma.Submarine",
            Self::Health(_) => "Barotrauma.CharacterHealth",
            Self::Body(_) => "Barotrauma.AnimController",
            Self::Info(_) => "Barotrauma.CharacterInfo",
            Self::Job(_) => "Barotrauma.Job",
            Self::Params(_) => "Barotrauma.CharacterParams",
            Self::Inventory(_) => "Barotrauma.Inventory",
            Self::Affliction(..) | Self::NewAffliction(..) => "Barotrauma.Affliction",
            Self::AfflictionPrefab(_) => "Barotrauma.AfflictionPrefab",
            Self::ItemPrefab(_) => "Barotrauma.ItemPrefab",
            Self::CharacterPrefab(_) => "Barotrauma.CharacterPrefab",
            Self::Modifier(_) => "Barotrauma.DamageModifier",
            Self::Element(_) => "Barotrauma.ContentXElement",
            Self::Identifier(_) => "Barotrauma.Identifier",
            Self::Text(_) => "Barotrauma.LocalizedString",
            Self::Enum(of, _) => of.name,
            Self::Vector(_) => "Microsoft.Xna.Framework.Vector2",
            Self::Rectangle(_) => "Microsoft.Xna.Framework.Rectangle",
            Self::Color(_) => "Microsoft.Xna.Framework.Color",
            Self::Type(name) | Self::Collection(name) => name,
            Self::Unknown(name) => name.as_str(),
            Self::Widget(_) | Self::Part(_) => "Barotrauma.GUIComponent",
            Self::WidgetPlace(_) | Self::Draft(_) => "Barotrauma.RectTransform",
            Self::WidgetFont(_) => "Barotrauma.GUIFont",
            Self::Names(name) => name,
            Self::Message(_) => "Barotrauma.Networking.WriteOnlyMessage",
            Self::Client(_) => "Barotrauma.Networking.Client",
            Self::Connection(_) => "Barotrauma.Networking.NetworkConnection",
            Self::AttackResult(_) => "Barotrauma.AttackResult",
            Self::Method(_) => "function",
        };
        name.to_owned()
    }

    /// What `tostring` gives.
    pub(super) fn text(&self, world: &World) -> String {
        match self {
            Self::Target(Target::Character(e)) => crate::facts::character_name(world, *e),
            Self::Target(Target::Item(e)) => {
                let id = scripting::id_of(world, *e).map_or(0, |id| id.0);
                let name = crate::facts::item_prefab(world, *e).map(|p| p.identifier.clone());
                format!("{} (ID: {id})", name.unwrap_or_default())
            }
            Self::Identifier(text) | Self::Text(text) => text.to_string(),
            Self::Enum(of, value) => of.text(*value),
            Self::Vector(v) => {
                let [x, y] = v.get();
                format!("{{X:{x} Y:{y}}}")
            }
            Self::Rectangle([x, y, w, h]) => {
                format!("{{X:{x} Y:{y} Width:{w} Height:{h}}}")
            }
            Self::Color([r, g, b, a]) => format!("{{R:{r} G:{g} B:{b} A:{a}}}"),
            Self::Method(method) => format!("function: {}", method.1),
            other => other.type_name(world),
        }
    }

    pub(super) fn hash_value(&self) -> u64 {
        let number = |kind: u64, n: u64| (kind << 56) ^ n;
        let entity = |kind, e: &Entity| number(kind, e.to_bits());
        match self {
            Self::Target(target) => entity(1, &target.entity()),
            Self::Gap(e) => entity(2, e),
            Self::Submarine(i) => number(3, *i as u64),
            Self::Health(e) | Self::Body(e) | Self::Info(e) | Self::Params(e) | Self::Job(e) => {
                entity(4, e)
            }
            Self::CharacterPrefab(e) => entity(5, e),
            Self::Affliction(e, id) => entity(6, e) ^ id,
            Self::Inventory(id) => number(7, u64::from(id.0)),
            Self::AfflictionPrefab(i) | Self::ItemPrefab(i) => number(8, *i as u64),
            Self::Enum(_, v) => number(9, *v as u64),
            Self::Widget(id) | Self::WidgetPlace(id) => number(12, u64::from(id.0)),
            Self::Client(id) | Self::Connection(id) => number(13, u64::from(*id)),
            Self::Identifier(text) | Self::Text(text) => { text.as_str().bytes() }
                .fold(10, |h: u64, b| {
                    h.wrapping_mul(31) ^ u64::from(b.to_ascii_lowercase())
                }),
            _ => 11,
        }
    }

    /// Whether it equals a value that is not the same: names ignore case, and a value of an
    /// enumeration equals its number.
    pub(super) fn equals(&self, other: &Value) -> bool {
        let same = |a: &Str, b: &str| {
            a.as_str().len() == b.len() && a.as_str().to_lowercase() == b.to_lowercase()
        };
        match (self, other) {
            (Self::Identifier(a), Value::Object(Self::Identifier(b))) => same(a, b.as_str()),
            (Self::Identifier(a), Value::Str(b)) => same(a, b.as_str()),
            (Self::Identifier(a), Value::Nil) => a.as_str().is_empty(),
            (Self::Text(a), Value::Str(b) | Value::Object(Self::Text(b))) => a == b,
            (Self::Enum(_, a), Value::Number(b)) => f64::from(*a) == *b,
            _ => false,
        }
    }
}

/// Calculations with points.
pub(super) fn arithmetic(with: Arithmetic, a: &Value, b: &Value) -> Option<Value> {
    let each = |a: [f32; 2], b: [f32; 2]| -> Option<[f32; 2]> {
        let one = |a: f32, b: f32| {
            Some(match with {
                Arithmetic::Add => a + b,
                Arithmetic::Subtract => a - b,
                Arithmetic::Multiply => a * b,
                Arithmetic::Divide => a / b,
                _ => return None,
            })
        };
        Some([one(a[0], b[0])?, one(a[1], b[1])?])
    };
    let sums = matches!(with, Arithmetic::Add | Arithmetic::Subtract);
    let result = match (vector(a), vector(b), a.number(), b.number()) {
        (Some(a), Some(b), ..) => each(a, b)?,
        (Some(a), None, _, Some(b)) if !sums => each(a, [b as f32; 2])?,
        (None, Some(b), Some(a), _) if with == Arithmetic::Multiply => each([a as f32; 2], b)?,
        _ => return None,
    };
    Some(Thing::point(result).into())
}
