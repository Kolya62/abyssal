// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The steps a function consists of. They work on a stack: a function's variables lie at its bottom, in
//! places known beforehand, and the values being worked with above them.

use std::sync::Arc;

use crate::host::Arithmetic;
use crate::value::Str;

/// A place in the part of the stack that belongs to a call.
pub(crate) type Slot = u16;

/// "However many there are."
pub(crate) const ALL: u16 = u16::MAX;

/// One step. "Takes" and "gives" mean the top of the stack.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Op {
    Nil,
    True,
    False,
    Constant(u16),
    /// Gives a variable.
    Local(Slot),
    /// Takes the new value of a variable.
    SetLocal(Slot),
    /// The same for a variable that functions share.
    Shared(Slot),
    SetShared(Slot),
    /// Makes the variable at a place one that functions share.
    Share(Slot),
    Captured(u16),
    SetCaptured(u16),
    Global(u16),
    /// Takes the new value.
    SetGlobal(u16),
    /// Takes a key and what has it, gives the value.
    Index,
    /// The key is a constant.
    Field(u16),
    /// Takes a value, and sets it with the thing and key at a place.
    SetIndex(Slot),
    /// Takes a thing, gives its method and the thing.
    Method(u16),
    Table,
    /// Takes everything above a table at a place as items from a number on.
    Items(Slot, u16),
    /// Takes a key and its value, for the table below them.
    Pair,
    Function(u16),
    /// The function's further arguments: so many of them.
    Rest(u16),
    /// Calls the function at a place with everything above it, and puts so many results in their
    /// place.
    Call(Slot, u16),
    /// The same after [`Op::Method`].
    CallMethod(Slot, u16),
    /// Gives back everything from a place on.
    Return(Slot),
    /// Leaves so much of the stack.
    Keep(Slot),
    Jump(u32),
    /// Takes a value.
    JumpIfNot(u32),
    /// Leaves the value there when it jumps, takes it otherwise.
    JumpIfNotOr(u32),
    JumpIfOr(u32),
    /// Checks the first, last and step value of a loop at a place.
    Count(Slot),
    /// Gives the next number of such a loop, or jumps.
    CountOn(Slot, u32),
    CountStep(Slot),
    /// Prepares the three values of a loop over something.
    Each(Slot),
    /// Calls the iterator of such a loop for so many values.
    EachCall(Slot, u16),
    /// Jumps when there was none.
    EachOn(Slot, u32),
    Arithmetic(Arithmetic),
    /// Takes two values, gives whether they are equal, or unequal.
    Equal(bool),
    Less,
    LessEqual,
    /// Exchanges the two values on top.
    Swap,
    /// Puts so many values together.
    Concat(u16),
    Minus,
    Not,
    Length,
}

/// A number or a text of the script.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Constant {
    Number(f64),
    Text(Str),
}

/// Where a function finds a captured variable when it is made.
#[derive(Debug, Clone, Copy)]
pub(crate) enum From {
    Slot(Slot),
    Captured(u16),
}

/// A function ready to run.
#[derive(Debug)]
pub(crate) struct Proto {
    pub script: Arc<str>,
    pub name: String,
    pub parameters: usize,
    pub rest: bool,
    pub code: Vec<Op>,
    /// The line of every step.
    pub lines: Vec<u32>,
    pub constants: Vec<Constant>,
    pub functions: Vec<Arc<Proto>>,
    pub captures: Vec<From>,
}

impl Proto {
    /// "script:line" of the step before a place.
    pub fn place(&self, next: usize) -> String {
        let line = self.lines.get(next.saturating_sub(1)).copied();
        format!("{}:{}", self.script, line.unwrap_or(0))
    }
}
