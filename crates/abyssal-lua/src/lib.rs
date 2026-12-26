// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! An interpreter for the scripts of mods: Lua 5.2 as LuaCs understands it
//! (`docs/specs/lua-mods.md` §3).
//!
//! It differs from the usual interpreters where scripts for LuaCs rely on it: loops over tables go in
//! the order in which the keys came, and a loop can go over a collection itself. It needs no C, never
//! touches files or the network, and stops scripts that do not end.
//!
//! The program that runs scripts is a [`Host`]: it says what its things are and what they can do, and
//! lends its state to scripts for the time of a call.

mod code;
mod compile;
mod error;
mod host;
mod lexer;
mod library;
mod parser;
mod run;
mod store;
mod table;
mod tree;
mod value;
mod vm;

pub use error::{Details, Error, SyntaxError};
pub use host::{Arithmetic, Body, Host, Native, Result, Values};
pub use library::Args;
pub use value::{
    CellId, FunctionId, Str, TableId, ThreadId, Value, Walk, number_text, parse_number,
};
pub use vm::{KeptId, Vm};
