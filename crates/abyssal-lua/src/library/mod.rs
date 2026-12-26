// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The functions every script can use. There are none for files, programs or the network: what of that
//! a script may do is the host's business.

use crate::error::Error;
use crate::host::{Body, Host, Native, Result};
use crate::value::{Str, TableId, Value};
use crate::vm::Vm;

mod base;
mod bits;
pub(crate) mod coroutine;
mod format;
mod json;
mod math;
mod os;
mod pattern;
pub(crate) mod string;
mod table;

/// Gives a new machine all functions.
pub(crate) fn open<H: Host>(vm: &mut Vm<H>) {
    let globals = vm.globals();
    vm.set(globals, "_G", globals);
    vm.set(globals, "_VERSION", "Lua 5.2");
    base::open(vm, globals);
    let strings = vm.strings;
    string::open(vm, strings);
    vm.set(globals, "string", strings);
    let mut section = |name: &str, open: fn(&mut Vm<H>, TableId)| {
        let table = vm.new_table();
        open(vm, table);
        vm.set(globals, name, table);
    };
    section("table", table::open);
    section("math", math::open);
    section("bit32", bits::open);
    section("json", json::open);
    section("os", os::open);
    section("coroutine", coroutine::open);
}

/// Gives a table functions with their names.
fn add<H: Host>(vm: &mut Vm<H>, table: TableId, functions: &[(&'static str, Body<H>)]) {
    for &(name, call) in functions {
        vm.set_native(table, Native { name, call });
    }
}

/// The arguments of a function, with the messages when they do not fit.
pub struct Args<'a, H: Host> {
    /// The function, for messages.
    pub name: &'static str,
    /// What it was given.
    pub values: &'a [Value<H>],
}

impl<H: Host> Args<'_, H> {
    /// An argument, counted from 0; `nil` when it was not given.
    #[must_use]
    pub fn get(&self, i: usize) -> Value<H> {
        self.values.get(i).cloned().unwrap_or_default()
    }

    fn wrong(&self, i: usize, expected: &str) -> Error<H> {
        Error::argument(i + 1, self.name, expected, &self.get(i))
    }

    /// A number.
    pub fn number(&self, i: usize) -> Result<f64, H> {
        self.get(i).number().ok_or_else(|| self.wrong(i, "number"))
    }

    /// A number that may be missing.
    pub fn number_or(&self, i: usize, or: f64) -> Result<f64, H> {
        if self.get(i).is_nil() {
            return Ok(or);
        }
        self.number(i)
    }

    /// A text; numbers are written out.
    pub fn text(&self, i: usize) -> Result<Str, H> {
        self.get(i).string().ok_or_else(|| self.wrong(i, "string"))
    }

    /// A table.
    pub fn table(&self, i: usize) -> Result<TableId, H> {
        match self.values.get(i) {
            Some(Value::Table(id)) => Ok(*id),
            _ => Err(self.wrong(i, "table")),
        }
    }
}
