// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the interpreter asks of the program that runs it.

use std::fmt;

use crate::error::Error;
use crate::value::{Str, Value};
use crate::vm::Vm;

/// The result of anything a script does.
pub type Result<T, H> = std::result::Result<T, Error<H>>;

/// What a function gets and gives.
pub type Values<H> = Vec<Value<H>>;

/// A function of the engine as scripts call it.
pub struct Native<H: Host> {
    /// Its name, for messages.
    pub name: &'static str,
    /// What it does.
    pub call: Body<H>,
}

/// The code of a [`Native`].
pub type Body<H> = for<'a, 'b, 'c> fn(
    &'a mut Vm<H>,
    &'b mut <H as Host>::Context<'c>,
    Values<H>,
) -> Result<Values<H>, H>;

impl<H: Host> Clone for Native<H> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<H: Host> Copy for Native<H> {}

impl<H: Host> PartialEq for Native<H> {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && std::ptr::fn_addr_eq(self.call, other.call)
    }
}

impl<H: Host> fmt::Debug for Native<H> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.name.fmt(f)
    }
}

/// A calculation with two values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Arithmetic {
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
    Power,
}

/// The program that runs scripts: its things, and what they do.
pub trait Host: Sized + fmt::Debug + 'static {
    /// Something of the program that a script can hold.
    type Object: Clone + PartialEq + fmt::Debug + Send + Sync;

    /// What the program lends to scripts for the time of a call.
    type Context<'a>;

    /// A hash of an object, equal for equal objects.
    fn hash(object: &Self::Object) -> u64;

    /// `object.key`, and what `object:key(…)` calls.
    fn index(
        vm: &mut Vm<Self>,
        cx: &mut Self::Context<'_>,
        object: &Self::Object,
        key: &Value<Self>,
    ) -> Result<Value<Self>, Self>;

    /// `object.key = value`.
    fn set_index(
        vm: &mut Vm<Self>,
        cx: &mut Self::Context<'_>,
        object: &Self::Object,
        key: &Value<Self>,
        value: Value<Self>,
    ) -> Result<(), Self>;

    /// `object(…)`.
    fn call(
        vm: &mut Vm<Self>,
        cx: &mut Self::Context<'_>,
        object: &Self::Object,
        args: Values<Self>,
    ) -> Result<Values<Self>, Self>;

    /// An object as text.
    fn text(vm: &mut Vm<Self>, cx: &mut Self::Context<'_>, object: &Self::Object) -> Str;

    /// Whether an object equals something that is not the same.
    fn equals(
        _vm: &mut Vm<Self>,
        _cx: &mut Self::Context<'_>,
        _object: &Self::Object,
        _other: &Value<Self>,
    ) -> bool {
        false
    }

    /// Whether `a < b`; one of them is an object. `None`: they cannot be compared.
    fn less(_a: &Value<Self>, _b: &Value<Self>) -> Option<bool> {
        None
    }

    /// Calculates; one of the values is an object. `None`: there is no such calculation.
    fn arithmetic(_with: Arithmetic, _a: &Value<Self>, _b: &Value<Self>) -> Option<Value<Self>> {
        None
    }

    /// The things in a collection, for loops over it and for `#`. `None`: it is no collection.
    fn items(
        _vm: &mut Vm<Self>,
        _cx: &mut Self::Context<'_>,
        _object: &Self::Object,
    ) -> Option<Values<Self>> {
        None
    }
}
