// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a script's variables hold, and how it is written out.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::code::Proto;
use crate::host::{Host, Native};

/// A string with its hash.
#[derive(Clone)]
pub struct Str(Arc<Text>);

struct Text {
    hash: u64,
    text: Box<str>,
}

impl Str {
    /// A string of a script.
    #[must_use]
    pub fn new(text: &str) -> Self {
        // FNV-1a: names are short.
        let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
        Self(Arc::new(Text {
            hash,
            text: text.into(),
        }))
    }

    /// The text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0.text
    }

    /// The hash of the text, with its bits well mixed.
    pub(crate) fn hash_value(&self) -> u64 {
        mix(self.0.hash)
    }
}

/// Spreads what tells two hashes apart over all bits.
pub(crate) fn mix(hash: u64) -> u64 {
    let h = (hash ^ (hash >> 32)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^ (h >> 29)
}

impl PartialEq for Str {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
            || (self.0.hash == other.0.hash && self.0.text == other.0.text)
    }
}

impl Eq for Str {}

impl Hash for Str {
    fn hash<S: Hasher>(&self, state: &mut S) {
        state.write_u64(self.0.hash);
    }
}

impl fmt::Debug for Str {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(f)
    }
}

impl fmt::Display for Str {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(f)
    }
}

impl From<&str> for Str {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident),*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name(pub(crate) u32);
    )*};
}

ids! {
    /// A table of a [`crate::Vm`].
    TableId,
    /// A function written in Lua.
    FunctionId,
    /// A variable that a function has captured.
    CellId,
    /// A coroutine.
    ThreadId
}

/// A function of a script with the variables it has captured.
#[derive(Clone)]
pub(crate) struct Closure {
    pub proto: Arc<Proto>,
    pub cells: Arc<[CellId]>,
}

/// What a loop goes over when it was given a collection instead of an iterator.
#[derive(Debug)]
pub struct Walk<H: Host> {
    /// What each round gives: one value, or two for `pairs`.
    pub(crate) items: Vec<[Value<H>; 2]>,
}

/// What a variable holds.
#[derive(Default)]
pub enum Value<H: Host> {
    /// Nothing.
    #[default]
    Nil,
    /// A truth value.
    Bool(bool),
    /// A number.
    Number(f64),
    /// A string.
    Str(Str),
    /// A table.
    Table(TableId),
    /// A function written in Lua.
    Function(FunctionId),
    /// A function of the engine.
    Native(Native<H>),
    /// A coroutine.
    Thread(ThreadId),
    /// Something of the game.
    Object(H::Object),
    /// The rounds of a loop over a collection.
    Walk(Arc<Walk<H>>),
    /// A captured variable in its place on the stack. Scripts never see it.
    #[doc(hidden)]
    Cell(CellId),
}

impl<H: Host> Clone for Value<H> {
    fn clone(&self) -> Self {
        match self {
            Self::Nil => Self::Nil,
            Self::Bool(v) => Self::Bool(*v),
            Self::Number(v) => Self::Number(*v),
            Self::Str(v) => Self::Str(v.clone()),
            Self::Table(v) => Self::Table(*v),
            Self::Function(v) => Self::Function(*v),
            Self::Native(v) => Self::Native(*v),
            Self::Thread(v) => Self::Thread(*v),
            Self::Object(v) => Self::Object(v.clone()),
            Self::Walk(v) => Self::Walk(Arc::clone(v)),
            Self::Cell(v) => Self::Cell(*v),
        }
    }
}

impl<H: Host> fmt::Debug for Value<H> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nil => f.write_str("nil"),
            Self::Bool(v) => v.fmt(f),
            Self::Number(v) => f.write_str(&number_text(*v)),
            Self::Str(v) => v.fmt(f),
            Self::Table(v) => v.fmt(f),
            Self::Function(v) => v.fmt(f),
            Self::Native(v) => v.name.fmt(f),
            Self::Thread(v) => v.fmt(f),
            Self::Object(v) => v.fmt(f),
            Self::Walk(_) => f.write_str("walk"),
            Self::Cell(v) => v.fmt(f),
        }
    }
}

/// Raw equality: what is the same without asking any script or the game.
impl<H: Host> PartialEq for Value<H> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Nil, Self::Nil) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Number(a), Self::Number(b)) => a == b,
            (Self::Str(a), Self::Str(b)) => a == b,
            (Self::Table(a), Self::Table(b)) => a == b,
            (Self::Function(a), Self::Function(b)) => a == b,
            (Self::Native(a), Self::Native(b)) => a == b,
            (Self::Thread(a), Self::Thread(b)) => a == b,
            (Self::Object(a), Self::Object(b)) => a == b,
            (Self::Walk(a), Self::Walk(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl<H: Host> Value<H> {
    /// A string value.
    #[must_use]
    pub fn text(text: &str) -> Self {
        Self::Str(Str::new(text))
    }

    /// Whether nothing is there.
    #[must_use]
    pub fn is_nil(&self) -> bool {
        matches!(self, Self::Nil)
    }

    /// Everything but `nil` and `false`.
    #[must_use]
    pub fn truthy(&self) -> bool {
        !matches!(self, Self::Nil | Self::Bool(false))
    }

    /// The number, also one written in a string.
    #[must_use]
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(v) => Some(*v),
            Self::Str(s) => parse_number(s.as_str()),
            _ => None,
        }
    }

    /// The string; a number is written out.
    #[must_use]
    pub fn string(&self) -> Option<Str> {
        match self {
            Self::Str(s) => Some(s.clone()),
            Self::Number(v) => Some(Str::new(&number_text(*v))),
            _ => None,
        }
    }

    /// The name of the type, as `type` tells it.
    #[must_use]
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Nil => "nil",
            Self::Bool(_) => "boolean",
            Self::Number(_) => "number",
            Self::Str(_) => "string",
            Self::Table(_) => "table",
            Self::Function(_) | Self::Native(_) => "function",
            Self::Thread(_) => "thread",
            Self::Object(_) | Self::Walk(_) | Self::Cell(_) => "userdata",
        }
    }
}

macro_rules! from {
    ($($from:ty => |$v:ident| $to:expr),* $(,)?) => {$(
        impl<H: Host> From<$from> for Value<H> {
            fn from($v: $from) -> Self {
                $to
            }
        }
    )*};
}

from! {
    bool => |v| Self::Bool(v),
    f64 => |v| Self::Number(v),
    f32 => |v| Self::Number(f64::from(v)),
    i32 => |v| Self::Number(f64::from(v)),
    u32 => |v| Self::Number(f64::from(v)),
    u16 => |v| Self::Number(f64::from(v)),
    u8 => |v| Self::Number(f64::from(v)),
    usize => |v| Self::Number(v as f64),
    &str => |v| Self::text(v),
    String => |v| Self::text(&v),
    Str => |v| Self::Str(v),
    TableId => |v| Self::Table(v),
    Native<H> => |v| Self::Native(v),
}

impl<H: Host, T: Into<Self>> From<Option<T>> for Value<H> {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Nil, Into::into)
    }
}

/// A number as scripts see it written: the shortest form that reads back as the same number, with an
/// exponent when it is very large or very small (as LuaCs writes them).
#[must_use]
pub fn number_text(v: f64) -> String {
    if v.is_nan() {
        return "NaN".to_owned();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    let size = v.abs();
    if size == 0.0 || (1e-5..1e15).contains(&size) {
        return v.to_string();
    }
    let text = format!("{v:e}");
    let Some((digits, exponent)) = text.split_once('e') else {
        return text;
    };
    let (sign, exponent) = match exponent.strip_prefix('-') {
        Some(e) => ('-', e),
        None => ('+', exponent),
    };
    format!("{digits}E{sign}{exponent:0>2}")
}

/// The number a text says: decimal or hexadecimal, with white space around it.
#[must_use]
pub fn parse_number(text: &str) -> Option<f64> {
    let text = text.trim();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let hex = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"));
    let value = if let Some(hex) = hex {
        hexadecimal(hex)?
    } else if digits.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        digits.parse().ok()?
    } else {
        return None;
    };
    Some(if negative { -value } else { value })
}

/// `1F.8p2` after its `0x`.
fn hexadecimal(text: &str) -> Option<f64> {
    let (digits, exponent) = match text.split_once(['p', 'P']) {
        Some((digits, exponent)) => (digits, exponent.parse::<i32>().ok()?),
        None => (text, 0),
    };
    let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() && part.is_empty() {
        return None;
    }
    let mut value = 0.0;
    for c in whole.chars() {
        value = value * 16.0 + f64::from(c.to_digit(16)?);
    }
    let mut unit = 1.0 / 16.0;
    for c in part.chars() {
        value += f64::from(c.to_digit(16)?) * unit;
        unit /= 16.0;
    }
    Some(value * 2f64.powi(exponent))
}
