// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Values between the simulation and C# as bytes. The other end is `compat/src/Abyssal.Bridge/Wire.cs`: one byte
//! for the kind, then the value, numbers with the lowest byte first.

use abyssal_sim::sim::scripting::{Arg, Target};
use bevy_ecs::prelude::Entity;

/// A value.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Value {
    /// Nothing.
    #[default]
    Nothing,
    /// True or false.
    Flag(bool),
    /// Any number.
    Number(f64),
    /// A text or an identifier.
    Text(String),
    /// A place or a direction.
    Point([f32; 2]),
    /// Something in the world.
    Thing(Target),
    /// Several values.
    List(Vec<Self>),
    /// An affliction by the place of its prefab, and how strong it is.
    Strength(i32, f32),
    /// Plain bytes.
    Bytes(Vec<u8>),
    /// The health of a character.
    Health(Entity),
    /// The body of a character.
    Body(Entity),
    /// What an attack has done: strengths, and the damage.
    Attack(Vec<Self>, f32),
    /// An element of the content as text.
    Element(String),
}

/// Bytes that are no value.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("the bytes are no value: {0}")]
pub struct WireError(&'static str);

type Result<T> = std::result::Result<T, WireError>;

macro_rules! from {
    ($($from:ty => |$v:ident| $value:expr),* $(,)?) => {
        $(impl From<$from> for Value {
            fn from($v: $from) -> Self {
                $value
            }
        })*
    };
}

from! {
    bool => |v| Self::Flag(v),
    f64 => |v| Self::Number(v),
    f32 => |v| Self::Number(f64::from(v)),
    i32 => |v| Self::Number(f64::from(v)),
    u32 => |v| Self::Number(f64::from(v)),
    u16 => |v| Self::Number(f64::from(v)),
    u8 => |v| Self::Number(f64::from(v)),
    usize => |v| Self::Number(v as f64),
    &str => |v| Self::Text(v.to_owned()),
    String => |v| Self::Text(v),
    [f32; 2] => |v| Self::Point(v),
    Target => |v| Self::Thing(v),
    Vec<Value> => |v| Self::List(v),
}

impl<T: Into<Self>> From<Option<T>> for Value {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Nothing, Into::into)
    }
}

impl FromIterator<Self> for Value {
    fn from_iter<I: IntoIterator<Item = Self>>(all: I) -> Self {
        Self::List(all.into_iter().collect())
    }
}

/// A list of values of different kinds.
macro_rules! list {
    ($($value:expr),* $(,)?) => {
        $crate::csharp::wire::Value::List(vec![$($crate::csharp::wire::Value::from($value)),*])
    };
}
pub(super) use list;

fn block(to: &mut Vec<u8>, bytes: &[u8]) {
    to.extend((bytes.len() as i32).to_le_bytes());
    to.extend(bytes);
}

impl Value {
    /// Writes it behind what is there.
    pub fn write(&self, to: &mut Vec<u8>) {
        let tagged = |to: &mut Vec<u8>, tag: u8, bytes: &[u8]| {
            to.push(tag);
            block(to, bytes);
        };
        match self {
            Self::Nothing => to.push(0),
            Self::Flag(v) => to.push(1 + u8::from(*v)),
            Self::Number(v) => {
                to.push(3);
                to.extend(v.to_le_bytes());
            }
            Self::Text(v) => tagged(to, 4, v.as_bytes()),
            Self::Point([x, y]) => {
                to.push(5);
                to.extend(x.to_le_bytes());
                to.extend(y.to_le_bytes());
            }
            Self::Thing(target) => thing(to, *target),
            Self::List(all) => {
                to.push(7);
                to.extend((all.len() as i32).to_le_bytes());
                for one in all {
                    one.write(to);
                }
            }
            Self::Strength(prefab, amount) => {
                to.push(8);
                to.extend(prefab.to_le_bytes());
                to.extend(amount.to_le_bytes());
            }
            Self::Bytes(v) => tagged(to, 9, v),
            Self::Health(e) => {
                to.push(10);
                thing(to, Target::Character(*e));
            }
            Self::Body(e) => {
                to.push(11);
                thing(to, Target::Character(*e));
            }
            Self::Attack(all, damage) => {
                to.push(12);
                to.push(7);
                to.extend((all.len() as i32).to_le_bytes());
                for one in all {
                    one.write(to);
                }
                to.extend(damage.to_le_bytes());
            }
            Self::Element(text) => tagged(to, 13, text.as_bytes()),
        }
    }

    /// Reads one value from the front.
    pub fn read(from: &mut &[u8]) -> Result<Self> {
        Self::read_in(from, 0)
    }

    fn read_in(from: &mut &[u8], depth: u32) -> Result<Self> {
        if depth > 32 {
            return Err(WireError("lists too deep in one another"));
        }
        let text =
            |bytes: Vec<u8>| String::from_utf8(bytes).map_err(|_| WireError("a text that is none"));
        Ok(match take::<1>(from)?[0] {
            0 => Self::Nothing,
            1 => Self::Flag(false),
            2 => Self::Flag(true),
            3 => Self::Number(f64::from_le_bytes(take(from)?)),
            4 => Self::Text(text(read_block(from)?)?),
            5 => Self::Point([
                f32::from_le_bytes(take(from)?),
                f32::from_le_bytes(take(from)?),
            ]),
            6 => Self::Thing(read_thing(from)?),
            7 => {
                let count = length(from)?;
                let mut all = Vec::with_capacity(count.min(from.len()));
                for _ in 0..count {
                    all.push(Self::read_in(from, depth + 1)?);
                }
                Self::List(all)
            }
            8 => Self::Strength(
                i32::from_le_bytes(take(from)?),
                f32::from_le_bytes(take(from)?),
            ),
            9 => Self::Bytes(read_block(from)?),
            tag @ (10 | 11) => match Self::read_in(from, depth + 1)? {
                Self::Thing(Target::Character(e)) if tag == 10 => Self::Health(e),
                Self::Thing(Target::Character(e)) => Self::Body(e),
                _ => return Err(WireError("nobody's health")),
            },
            12 => match Self::read_in(from, depth + 1)? {
                Self::List(all) => Self::Attack(all, f32::from_le_bytes(take(from)?)),
                _ => return Err(WireError("an attack without afflictions")),
            },
            13 => Self::Element(text(read_block(from)?)?),
            _ => return Err(WireError("an unknown kind")),
        })
    }

    // --- what is asked of a value; one of another kind says nothing ---

    /// The number.
    #[must_use]
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(v) => Some(*v),
            _ => None,
        }
    }

    /// Whether it is `true`.
    #[must_use]
    pub fn is_true(&self) -> bool {
        matches!(self, Self::Flag(true))
    }

    /// The text.
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::Text(v) => v,
            _ => "",
        }
    }

    /// The thing of the world.
    #[must_use]
    pub fn thing(&self) -> Option<Target> {
        match self {
            Self::Thing(v) => Some(*v),
            _ => None,
        }
    }

    /// The point.
    #[must_use]
    pub fn point(&self) -> Option<[f32; 2]> {
        match self {
            Self::Point(v) => Some(*v),
            _ => None,
        }
    }

    /// Its parts.
    #[must_use]
    pub fn list(&self) -> &[Self] {
        match self {
            Self::List(v) => v,
            _ => &[],
        }
    }

    /// Turns it into what hooks give and take.
    #[must_use]
    pub fn into_arg(self) -> Arg {
        match self {
            Self::Flag(v) => Arg::Bool(v),
            Self::Number(v) => Arg::Number(v),
            Self::Text(v) => Arg::Text(v),
            Self::Point(v) => Arg::Vector(v),
            Self::Thing(v) => Arg::Thing(v),
            Self::Health(e) => Arg::Health(e),
            Self::Body(e) => Arg::Body(e),
            Self::Strength(..) => strengths(&[self])
                .first()
                .map_or(Arg::Nil, |(p, s)| Arg::Affliction(*p, *s)),
            Self::Attack(all, damage) => Arg::AttackResult(strengths(&all), damage),
            Self::List(all) if matches!(all.first(), Some(Self::Strength(..))) => {
                Arg::Afflictions(strengths(&all))
            }
            // A line of the chat; who has said it does not change.
            Self::List(all) => match &all[..] {
                [Self::Text(name), Self::Text(text), Self::Number(kind), ..] => {
                    Arg::Message(name.clone(), text.clone(), *kind as i32, None)
                }
                _ => Arg::Things(all.into_iter().filter_map(|v| v.thing()).collect()),
            },
            _ => Arg::Nil,
        }
    }
}

/// Prefabs and strengths of afflictions; a number that is none is left out.
fn strengths(all: &[Value]) -> Vec<(usize, f32)> {
    let one = |v: &Value| match v {
        Value::Strength(prefab, amount) => Some((usize::try_from(*prefab).ok()?, *amount)),
        _ => None,
    };
    all.iter().filter_map(one).collect()
}

/// A request: what is wanted, and the values it needs.
#[must_use]
pub fn pack(what: &str, values: Vec<Value>) -> Vec<u8> {
    let mut bytes = Vec::new();
    Value::from(what).write(&mut bytes);
    Value::List(values).write(&mut bytes);
    bytes
}

/// Reads a request.
pub fn unpack(mut bytes: &[u8]) -> Result<(String, Vec<Value>)> {
    match (Value::read(&mut bytes)?, Value::read(&mut bytes)?) {
        (Value::Text(what), Value::List(values)) => Ok((what, values)),
        _ => Err(WireError("a request without a name")),
    }
}

fn take<const N: usize>(from: &mut &[u8]) -> Result<[u8; N]> {
    let (bytes, rest) = { from.split_first_chunk::<N>() }.ok_or(WireError("it ends too early"))?;
    *from = rest;
    Ok(*bytes)
}

fn length(from: &mut &[u8]) -> Result<usize> {
    usize::try_from(i32::from_le_bytes(take(from)?)).map_err(|_| WireError("a length below 0"))
}

fn read_block(from: &mut &[u8]) -> Result<Vec<u8>> {
    let length = length(from)?;
    let (bytes, rest) = from
        .split_at_checked(length)
        .ok_or(WireError("it ends too early"))?;
    *from = rest;
    Ok(bytes.to_vec())
}

fn thing(to: &mut Vec<u8>, target: Target) {
    let (kind, part) = match target {
        Target::Item(_) => (0, 0),
        Target::Component(_, k) => (1, k),
        Target::Character(_) => (2, 0),
        Target::Limb(_, k) => (3, k),
        Target::Hull(_) => (4, 0),
        Target::Structure(_) => (5, 0),
    };
    to.extend([6, kind]);
    to.extend(target.entity().to_bits().to_le_bytes());
    to.extend(part.to_le_bytes());
}

fn read_thing(from: &mut &[u8]) -> Result<Target> {
    let kind = take::<1>(from)?[0];
    let e = Entity::try_from_bits(u64::from_le_bytes(take(from)?));
    let part = u16::from_le_bytes(take(from)?);
    let e = e.ok_or(WireError("the number of nothing"))?;
    Ok(match kind {
        0 => Target::Item(e),
        1 => Target::Component(e, part),
        2 => Target::Character(e),
        3 => Target::Limb(e, part),
        4 => Target::Hull(e),
        5 => Target::Structure(e),
        _ => return Err(WireError("an unknown kind of things")),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn values_come_back() {
        let e = bevy_ecs::world::World::new().spawn_empty().id();
        let all = list![
            Value::Nothing,
            true,
            false,
            -1.5,
            "Привет",
            [1.0, -2.0],
            Target::Component(e, 3),
            Value::Strength(7, 0.5),
            Value::Bytes(vec![1, 2]),
            Value::Health(e),
            Value::Body(e),
            Value::Attack(vec![Value::Strength(1, 2.0)], 9.0),
            Value::Element("<a/>".to_owned()),
            Some(3.0),
            None::<f64>,
        ];
        let mut bytes = Vec::new();
        all.write(&mut bytes);
        let mut rest = &bytes[..];
        assert_eq!(Value::read(&mut rest).unwrap(), all);
        assert!(rest.is_empty());
        let request = pack("what", vec![1.0.into()]);
        assert_eq!(
            unpack(&request).unwrap(),
            ("what".to_owned(), vec![1.0.into()])
        );
        // The same bytes as `Wire.cs` writes.
        assert_eq!(
            pack("a", vec![true.into()]),
            [4, 1, 0, 0, 0, b'a', 7, 1, 0, 0, 0, 2]
        );
    }

    #[test]
    fn broken_bytes_are_refused() {
        for bytes in [
            &[][..],
            &[99],
            &[3, 0],
            &[4, 5, 0, 0, 0, b'a'],
            &[4, 1, 0, 0, 0, 0xff],
            &[7, 255, 255, 255, 255],
            &[7, 255, 255, 255, 127],
            &[6, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        ] {
            assert!(Value::read(&mut &bytes[..]).is_err(), "{bytes:?}");
        }
        let deep: Vec<u8> = [7, 1, 0, 0, 0].repeat(100);
        assert!(Value::read(&mut &deep[..]).is_err());
    }
}
